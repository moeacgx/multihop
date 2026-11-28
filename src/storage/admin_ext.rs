//! Storage operations the admin backend needs on top of the core data layer: short codes,
//! category maintenance, the monitor check log and read-only listings.

use std::collections::HashMap;

use rusqlite::{Connection, Result as SqlResult};

use super::{CategoryRecord, CloudflareMetadata, RootDomainRecord, Storage};
use super::{StorageError, StorageResult};

/// How many monitor check rows are kept. Older rows are dropped on every insert.
const MONITOR_LOG_LIMIT: i64 = 500;

/// One row of the monitor check log
#[derive(Debug, Clone, serde::Serialize)]
pub struct MonitorCheck {
    pub id: i64,
    pub root_domain: String,
    /// Unix seconds
    pub checked_at: i64,
    /// False when the check itself failed (the stored color was left alone)
    pub ok: bool,
    pub color: Option<String>,
    pub message: String,
}

pub fn init_tables(conn: &Connection) -> SqlResult<()> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS monitor_checks (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            root_domain TEXT NOT NULL,
            checked_at INTEGER NOT NULL,
            ok INTEGER NOT NULL CHECK(ok IN (0, 1)),
            color TEXT,
            message TEXT NOT NULL
        )",
        [],
    )?;
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_monitor_checks_domain ON monitor_checks(root_domain)",
        [],
    )?;
    Ok(())
}

fn row_to_domain(row: &rusqlite::Row<'_>) -> SqlResult<RootDomainRecord> {
    Ok(RootDomainRecord {
        root_domain: row.get(0)?,
        pool: row.get::<_, String>(1)?.parse().unwrap(),
        prefix: row.get(2)?,
        note: row.get(3)?,
        color: row
            .get::<_, Option<String>>(4)?
            .and_then(|s| s.parse().ok()),
        reason: row.get(5)?,
        pooled: row.get(6)?,
    })
}

impl Storage {
    /// Every root domain of the three pools: entry first, then transit, then exit
    pub fn list_all_domains(&self) -> StorageResult<Vec<RootDomainRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT root_domain, pool, prefix, note, color, reason, pooled FROM root_domains
             ORDER BY CASE pool WHEN 'entry' THEN 0 WHEN 'transit' THEN 1 ELSE 2 END, root_domain",
        )?;
        let rows = stmt
            .query_map([], row_to_domain)?
            .collect::<SqlResult<Vec<_>>>()?;
        Ok(rows)
    }

    /// Change the note of a root domain. The pool and the entry prefix never change.
    pub fn update_domain_note(
        &mut self,
        root_domain: &str,
        note: Option<String>,
    ) -> StorageResult<()> {
        let rows = self.conn.execute(
            "UPDATE root_domains SET note = ?2 WHERE root_domain = ?1",
            (root_domain, note),
        )?;
        if rows == 0 {
            return Err(StorageError::DomainNotFound(root_domain.to_string()));
        }
        Ok(())
    }

    /// Rename a category or change its note
    pub fn update_category(
        &mut self,
        id: i64,
        name: String,
        note: Option<String>,
    ) -> StorageResult<()> {
        let rows = self.conn.execute(
            "UPDATE categories SET name = ?2, note = ?3 WHERE id = ?1",
            (id, name, note),
        )?;
        if rows == 0 {
            return Err(StorageError::CategoryNotFound(id));
        }
        Ok(())
    }

    /// Delete a category. The URLs in it stay; only the links to the category go.
    pub fn delete_category(&mut self, id: i64) -> StorageResult<()> {
        self.conn
            .execute("DELETE FROM url_categories WHERE category_id = ?1", [id])?;
        let rows = self
            .conn
            .execute("DELETE FROM categories WHERE id = ?1", [id])?;
        if rows == 0 {
            return Err(StorageError::CategoryNotFound(id));
        }
        Ok(())
    }

    /// Number of URLs in each category, keyed by category ID
    pub fn category_url_counts(&self) -> StorageResult<HashMap<i64, i64>> {
        let mut stmt = self
            .conn
            .prepare("SELECT category_id, COUNT(*) FROM url_categories GROUP BY category_id")?;
        let rows = stmt
            .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))?
            .collect::<SqlResult<Vec<_>>>()?;
        Ok(rows.into_iter().collect())
    }

    /// Category IDs of every URL, keyed by URL ID
    pub fn url_category_map(&self) -> StorageResult<HashMap<i64, Vec<CategoryRecord>>> {
        let mut stmt = self.conn.prepare(
            "SELECT uc.url_id, c.id, c.name, c.note FROM url_categories uc
             INNER JOIN categories c ON c.id = uc.category_id ORDER BY c.name",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    CategoryRecord {
                        id: Some(row.get(1)?),
                        name: row.get(2)?,
                        note: row.get(3)?,
                    },
                ))
            })?
            .collect::<SqlResult<Vec<_>>>()?;
        let mut map: HashMap<i64, Vec<CategoryRecord>> = HashMap::new();
        for (url_id, category) in rows {
            map.entry(url_id).or_default().push(category);
        }
        Ok(map)
    }

    /// Replace the categories of a URL with exactly this set
    pub fn set_url_categories(&mut self, url_id: i64, category_ids: &[i64]) -> StorageResult<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM url_categories WHERE url_id = ?1", [url_id])?;
        for category_id in category_ids {
            tx.execute(
                "INSERT OR IGNORE INTO url_categories (url_id, category_id) VALUES (?1, ?2)",
                (url_id, category_id),
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// The (entry host, short code) of every URL that has one, keyed by URL ID
    pub fn short_code_map(&self) -> StorageResult<HashMap<i64, (String, String)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT url_id, entry_host, short_code FROM short_codes")?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, i64>(0)?, (row.get(1)?, row.get(2)?)))
            })?
            .collect::<SqlResult<Vec<_>>>()?;
        Ok(rows.into_iter().collect())
    }

    /// The (entry host, short code) of one URL
    pub fn get_url_short_code(&self, url_id: i64) -> StorageResult<Option<(String, String)>> {
        Ok(self.short_code_map()?.remove(&url_id))
    }

    /// Whether `short_code` on `entry_host` already belongs to a URL other than `url_id`
    pub fn short_code_taken(
        &self,
        entry_host: &str,
        short_code: &str,
        url_id: Option<i64>,
    ) -> StorageResult<bool> {
        let owner: Option<i64> = self
            .conn
            .query_row(
                "SELECT url_id FROM short_codes WHERE entry_host = ?1 AND short_code = ?2",
                (entry_host, short_code),
                |row| row.get(0),
            )
            .ok();
        Ok(match owner {
            Some(owner) => Some(owner) != url_id,
            None => false,
        })
    }

    /// Give a URL its short link `entry_host/short_code`, replacing the one it had.
    /// Fails when another URL already uses the same host and code.
    pub fn assign_short_code(
        &mut self,
        url_id: i64,
        entry_host: &str,
        short_code: &str,
    ) -> StorageResult<()> {
        if self.short_code_taken(entry_host, short_code, Some(url_id))? {
            return Err(StorageError::ShortCodeTaken(format!(
                "{}/{}",
                entry_host, short_code
            )));
        }
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM short_codes WHERE url_id = ?1", [url_id])?;
        tx.execute(
            "INSERT INTO short_codes (entry_host, short_code, url_id) VALUES (?1, ?2, ?3)",
            (entry_host, short_code, url_id),
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Cloudflare state of every root domain that has any
    pub fn list_cloudflare_metadata(&self) -> StorageResult<Vec<CloudflareMetadata>> {
        let domains: Vec<String> = {
            let mut stmt = self
                .conn
                .prepare("SELECT root_domain FROM cloudflare_metadata ORDER BY root_domain")?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<SqlResult<Vec<_>>>()?;
            rows
        };
        let mut out = Vec::with_capacity(domains.len());
        for domain in domains {
            if let Some(meta) = self.get_cloudflare_metadata(&domain)? {
                out.push(meta);
            }
        }
        Ok(out)
    }

    /// Append one monitor check to the log
    pub fn record_monitor_check(
        &mut self,
        root_domain: &str,
        ok: bool,
        color: Option<&str>,
        message: &str,
    ) -> StorageResult<()> {
        self.conn.execute(
            "INSERT INTO monitor_checks (root_domain, checked_at, ok, color, message)
             VALUES (?1, CAST(strftime('%s', 'now') AS INTEGER), ?2, ?3, ?4)",
            (root_domain, ok, color, message),
        )?;
        self.conn.execute(
            "DELETE FROM monitor_checks WHERE id <= (SELECT MAX(id) FROM monitor_checks) - ?1",
            [MONITOR_LOG_LIMIT],
        )?;
        Ok(())
    }

    /// The newest monitor checks, newest first
    pub fn recent_monitor_checks(&self, limit: i64) -> StorageResult<Vec<MonitorCheck>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, root_domain, checked_at, ok, color, message FROM monitor_checks
             ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = stmt
            .query_map([limit], |row| {
                Ok(MonitorCheck {
                    id: row.get(0)?,
                    root_domain: row.get(1)?,
                    checked_at: row.get(2)?,
                    ok: row.get(3)?,
                    color: row.get(4)?,
                    message: row.get(5)?,
                })
            })?
            .collect::<SqlResult<Vec<_>>>()?;
        Ok(rows)
    }

    /// When each root domain was last checked (unix seconds)
    pub fn last_check_times(&self) -> StorageResult<HashMap<String, i64>> {
        let mut stmt = self.conn.prepare(
            "SELECT root_domain, MAX(checked_at) FROM monitor_checks GROUP BY root_domain",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })?
            .collect::<SqlResult<Vec<_>>>()?;
        Ok(rows.into_iter().collect())
    }
}
