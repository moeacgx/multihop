//! The call log of the public API and the remote MCP, and the memory that makes a repeated write
//! harmless.
//!
//! The log keeps metadata only: when, which key (by name, so rows outlive a deleted key), which
//! channel and tool, the short link number, the outcome, the request id and the time it took.
//! It never holds a key or a request body. Rows older than 30 days go, and so do rows beyond the
//! newest 10000; the clean-up runs on every 50th insert, so it needs no timer.
//!
//! A write that carries a request id is remembered for 24 hours as (key, request id, what was
//! asked, the answer). The same request id with the same ask gets the first answer back and is
//! not run again; the same id with another ask is refused.

use std::sync::atomic::{AtomicU64, Ordering};

use rusqlite::{Connection, Result as SqlResult};

use super::{Storage, StorageResult};

const KEEP_SECONDS: i64 = 30 * 24 * 3600;
const KEEP_ROWS: i64 = 10_000;
const CLEAN_EVERY: u64 = 50;
const REPLAY_SECONDS: i64 = 24 * 3600;

static CALL_WRITES: AtomicU64 = AtomicU64::new(0);

/// One call to log
#[derive(Debug, Clone)]
pub struct ApiCall {
    pub key_id: i64,
    pub key_name: String,
    /// `mcp` or `api`
    pub channel: &'static str,
    /// A tool name for MCP, `METHOD /api/v1/路径` for the API
    pub operation: String,
    pub url_id: Option<i64>,
    pub ok: bool,
    /// Why it failed; short
    pub error: Option<String>,
    pub request_id: Option<String>,
    pub duration_ms: i64,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ApiCallRow {
    pub id: i64,
    /// Unix seconds
    pub at: i64,
    pub key_id: i64,
    pub key_name: String,
    pub channel: String,
    pub operation: String,
    pub url_id: Option<i64>,
    pub ok: bool,
    pub error: Option<String>,
    pub request_id: Option<String>,
    pub duration_ms: i64,
}

#[derive(Debug, Clone, Default)]
pub struct ApiCallFilter {
    pub key_id: Option<i64>,
    pub channel: Option<String>,
    pub ok: Option<bool>,
}

/// What a remembered write holds
#[derive(Debug, Clone)]
pub struct Replay {
    pub fingerprint: String,
    pub status: u16,
    pub body: String,
}

pub fn init_tables(conn: &Connection) -> SqlResult<()> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS api_calls (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            at INTEGER NOT NULL,
            key_id INTEGER NOT NULL,
            key_name TEXT NOT NULL,
            channel TEXT NOT NULL CHECK(channel IN ('mcp', 'api')),
            operation TEXT NOT NULL,
            url_id INTEGER,
            ok INTEGER NOT NULL CHECK(ok IN (0, 1)),
            error TEXT,
            request_id TEXT,
            duration_ms INTEGER NOT NULL
        )",
        [],
    )?;
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_api_calls_at ON api_calls(at)",
        [],
    )?;
    conn.execute(
        "CREATE TABLE IF NOT EXISTS api_idempotency (
            key_id INTEGER NOT NULL,
            request_id TEXT NOT NULL,
            fingerprint TEXT NOT NULL,
            status INTEGER NOT NULL,
            body TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            PRIMARY KEY (key_id, request_id)
        )",
        [],
    )?;
    Ok(())
}

/// Cut to the length the log keeps for a reason
fn short(text: &str) -> String {
    text.chars().take(200).collect()
}

impl Storage {
    pub fn record_api_call(&mut self, call: &ApiCall) -> StorageResult<()> {
        let now = crate::stats::now_unix();
        self.conn.execute(
            "INSERT INTO api_calls
                (at, key_id, key_name, channel, operation, url_id, ok, error, request_id, duration_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            (
                now,
                call.key_id,
                &call.key_name,
                call.channel,
                &call.operation,
                call.url_id,
                call.ok,
                call.error.as_deref().map(short),
                &call.request_id,
                call.duration_ms,
            ),
        )?;
        if CALL_WRITES
            .fetch_add(1, Ordering::Relaxed)
            .is_multiple_of(CLEAN_EVERY)
        {
            self.clean_api_calls(now)?;
        }
        Ok(())
    }

    /// Drop log rows past the keep window and the replay memory past its day
    pub fn clean_api_calls(&mut self, now: i64) -> StorageResult<()> {
        self.conn
            .execute("DELETE FROM api_calls WHERE at < ?1", [now - KEEP_SECONDS])?;
        self.conn.execute(
            "DELETE FROM api_calls WHERE id <= (
                SELECT id FROM api_calls ORDER BY id DESC LIMIT 1 OFFSET ?1
             )",
            [KEEP_ROWS],
        )?;
        self.conn.execute(
            "DELETE FROM api_idempotency WHERE created_at < ?1",
            [now - REPLAY_SECONDS],
        )?;
        Ok(())
    }

    /// One page of the log, newest first, and how many rows match
    pub fn list_api_calls(
        &self,
        filter: &ApiCallFilter,
        page: i64,
        page_size: i64,
    ) -> StorageResult<(i64, Vec<ApiCallRow>)> {
        let mut clause = String::from("WHERE 1 = 1");
        let mut args: Vec<rusqlite::types::Value> = Vec::new();
        if let Some(id) = filter.key_id {
            clause.push_str(" AND key_id = ?");
            args.push(id.into());
        }
        if let Some(channel) = &filter.channel {
            clause.push_str(" AND channel = ?");
            args.push(channel.clone().into());
        }
        if let Some(ok) = filter.ok {
            clause.push_str(" AND ok = ?");
            args.push(i64::from(ok).into());
        }
        let total: i64 = self.conn.query_row(
            &format!("SELECT COUNT(*) FROM api_calls {}", clause),
            rusqlite::params_from_iter(args.iter()),
            |row| row.get(0),
        )?;
        args.push(page_size.into());
        args.push(((page - 1).max(0) * page_size).into());
        let mut stmt = self.conn.prepare(&format!(
            "SELECT id, at, key_id, key_name, channel, operation, url_id, ok, error, request_id,
                    duration_ms
             FROM api_calls {} ORDER BY id DESC LIMIT ? OFFSET ?",
            clause
        ))?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(args.iter()), |row| {
                Ok(ApiCallRow {
                    id: row.get(0)?,
                    at: row.get(1)?,
                    key_id: row.get(2)?,
                    key_name: row.get(3)?,
                    channel: row.get(4)?,
                    operation: row.get(5)?,
                    url_id: row.get(6)?,
                    ok: row.get(7)?,
                    error: row.get(8)?,
                    request_id: row.get(9)?,
                    duration_ms: row.get(10)?,
                })
            })?
            .collect::<SqlResult<Vec<_>>>()?;
        Ok((total, rows))
    }

    /// What this key got for this request id in the last 24 hours, if anything
    pub fn find_replay(&self, key_id: i64, request_id: &str) -> StorageResult<Option<Replay>> {
        use rusqlite::OptionalExtension;
        let oldest = crate::stats::now_unix() - REPLAY_SECONDS;
        Ok(self
            .conn
            .query_row(
                "SELECT fingerprint, status, body FROM api_idempotency
                 WHERE key_id = ?1 AND request_id = ?2 AND created_at >= ?3",
                (key_id, request_id, oldest),
                |row| {
                    Ok(Replay {
                        fingerprint: row.get(0)?,
                        status: row.get::<_, i64>(1)? as u16,
                        body: row.get(2)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn remember_replay(
        &mut self,
        key_id: i64,
        request_id: &str,
        replay: &Replay,
    ) -> StorageResult<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO api_idempotency
                (key_id, request_id, fingerprint, status, body, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            (
                key_id,
                request_id,
                &replay.fingerprint,
                i64::from(replay.status),
                &replay.body,
                crate::stats::now_unix(),
            ),
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(key_id: i64, channel: &'static str, ok: bool) -> ApiCall {
        ApiCall {
            key_id,
            key_name: format!("key{}", key_id),
            channel,
            operation: "list_urls".to_string(),
            url_id: None,
            ok,
            error: (!ok).then(|| "x".repeat(500)),
            request_id: None,
            duration_ms: 3,
        }
    }

    #[test]
    fn the_log_filters_pages_and_cuts_long_reasons() {
        let mut storage = Storage::in_memory().unwrap();
        for i in 0..5 {
            storage.record_api_call(&call(1, "mcp", i != 0)).unwrap();
        }
        storage.record_api_call(&call(2, "api", true)).unwrap();
        let (total, rows) = storage
            .list_api_calls(&ApiCallFilter::default(), 1, 4)
            .unwrap();
        assert_eq!((total, rows.len()), (6, 4));
        assert_eq!(rows[0].channel, "api");
        let page2 = storage
            .list_api_calls(&ApiCallFilter::default(), 2, 4)
            .unwrap();
        assert_eq!(page2.1.len(), 2);
        let failed = ApiCallFilter {
            ok: Some(false),
            ..Default::default()
        };
        let (total, rows) = storage.list_api_calls(&failed, 1, 10).unwrap();
        assert_eq!(total, 1);
        assert_eq!(rows[0].error.as_deref().unwrap().chars().count(), 200);
        let by_key = ApiCallFilter {
            key_id: Some(2),
            channel: Some("api".to_string()),
            ..Default::default()
        };
        assert_eq!(storage.list_api_calls(&by_key, 1, 10).unwrap().0, 1);
    }

    #[test]
    fn old_rows_and_rows_beyond_the_cap_are_cleaned() {
        let mut storage = Storage::in_memory().unwrap();
        for _ in 0..3 {
            storage.record_api_call(&call(1, "api", true)).unwrap();
        }
        let now = crate::stats::now_unix();
        storage
            .conn
            .execute(
                "UPDATE api_calls SET at = ?1 WHERE id = 1",
                [now - 31 * 86400],
            )
            .unwrap();
        storage.clean_api_calls(now).unwrap();
        let all = storage
            .list_api_calls(&ApiCallFilter::default(), 1, 50)
            .unwrap();
        assert_eq!(all.0, 2);

        storage
            .conn
            .execute_batch(
                "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n WHERE x < 10050)
                 INSERT INTO api_calls (at, key_id, key_name, channel, operation, ok, duration_ms)
                 SELECT strftime('%s', 'now'), 1, 'k', 'api', 'op', 1, 1 FROM n;",
            )
            .unwrap();
        storage.clean_api_calls(now).unwrap();
        let total = storage
            .list_api_calls(&ApiCallFilter::default(), 1, 1)
            .unwrap()
            .0;
        assert_eq!(total, 10_000);
    }

    #[test]
    fn a_replay_is_found_for_the_same_key_until_it_is_a_day_old() {
        let mut storage = Storage::in_memory().unwrap();
        let replay = Replay {
            fingerprint: "f".to_string(),
            status: 201,
            body: "{}".to_string(),
        };
        storage.remember_replay(1, "r1", &replay).unwrap();
        assert_eq!(storage.find_replay(1, "r1").unwrap().unwrap().status, 201);
        assert!(storage.find_replay(2, "r1").unwrap().is_none());
        assert!(storage.find_replay(1, "r2").unwrap().is_none());
        storage
            .conn
            .execute(
                "UPDATE api_idempotency SET created_at = created_at - 90000",
                [],
            )
            .unwrap();
        assert!(storage.find_replay(1, "r1").unwrap().is_none());
    }
}
