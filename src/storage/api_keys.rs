//! API keys for the public `/api/v1` and the `multihop mcp` command. A key is `mh_` plus 32
//! random letters and digits. Only its SHA-256 is stored: the plain text is shown once, when the
//! key is made, and can never be read back.

use rand::distributions::Alphanumeric;
use rand::Rng;
use rusqlite::{Connection, OptionalExtension, Result as SqlResult};
use sha2::{Digest, Sha256};

use super::{Storage, StorageResult};

pub const KEY_PREFIX: &str = "mh_";
const KEY_RANDOM_LEN: usize = 32;
/// How many leading characters of a key stay readable, to tell keys apart in the list
const SHOWN_PREFIX_LEN: usize = 7;

/// A key as the admin lists it. It carries neither the hash nor the plain text.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ApiKeyRecord {
    pub id: i64,
    pub name: String,
    pub prefix: String,
    /// Unix seconds
    pub created_at: i64,
    /// Unix seconds of the last request that used the key
    pub last_used_at: Option<i64>,
    pub disabled: bool,
}

pub fn init_tables(conn: &Connection) -> SqlResult<()> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS api_keys (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            prefix TEXT NOT NULL,
            key_hash TEXT NOT NULL UNIQUE,
            created_at INTEGER NOT NULL,
            last_used_at INTEGER,
            disabled INTEGER NOT NULL DEFAULT 0 CHECK(disabled IN (0, 1))
        )",
        [],
    )?;
    Ok(())
}

/// Lower-case hex SHA-256 of a key
pub fn hash_key(key: &str) -> String {
    format!("{:x}", Sha256::digest(key.as_bytes()))
}

pub fn generate_key() -> String {
    let random: String = rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(KEY_RANDOM_LEN)
        .map(char::from)
        .collect();
    format!("{}{}", KEY_PREFIX, random)
}

impl Storage {
    /// Make a key. The plain text is returned here and nowhere else.
    pub fn create_api_key(&mut self, name: &str) -> StorageResult<(ApiKeyRecord, String)> {
        let key = generate_key();
        let prefix: String = key.chars().take(SHOWN_PREFIX_LEN).collect();
        let created_at = crate::stats::now_unix();
        self.conn.execute(
            "INSERT INTO api_keys (name, prefix, key_hash, created_at) VALUES (?1, ?2, ?3, ?4)",
            (name, &prefix, hash_key(&key), created_at),
        )?;
        let record = ApiKeyRecord {
            id: self.conn.last_insert_rowid(),
            name: name.to_string(),
            prefix,
            created_at,
            last_used_at: None,
            disabled: false,
        };
        Ok((record, key))
    }

    pub fn list_api_keys(&self) -> StorageResult<Vec<ApiKeyRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, prefix, created_at, last_used_at, disabled FROM api_keys ORDER BY id",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok(ApiKeyRecord {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    prefix: row.get(2)?,
                    created_at: row.get(3)?,
                    last_used_at: row.get(4)?,
                    disabled: row.get(5)?,
                })
            })?
            .collect::<SqlResult<Vec<_>>>()?;
        Ok(rows)
    }

    /// False when there is no such key
    pub fn set_api_key_disabled(&mut self, id: i64, disabled: bool) -> StorageResult<bool> {
        let rows = self.conn.execute(
            "UPDATE api_keys SET disabled = ?2 WHERE id = ?1",
            (id, disabled),
        )?;
        Ok(rows > 0)
    }

    /// False when there is no such key
    pub fn delete_api_key(&mut self, id: i64) -> StorageResult<bool> {
        let rows = self
            .conn
            .execute("DELETE FROM api_keys WHERE id = ?1", [id])?;
        Ok(rows > 0)
    }

    /// The id of the key when `key` is a known, enabled key; its last use is recorded.
    pub fn verify_api_key(&mut self, key: &str) -> StorageResult<Option<i64>> {
        if !key.starts_with(KEY_PREFIX) {
            return Ok(None);
        }
        let found: Option<(i64, bool)> = self
            .conn
            .query_row(
                "SELECT id, disabled FROM api_keys WHERE key_hash = ?1",
                [hash_key(key)],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        match found {
            Some((id, false)) => {
                self.conn.execute(
                    "UPDATE api_keys SET last_used_at = ?2 WHERE id = ?1",
                    (id, crate::stats::now_unix()),
                )?;
                Ok(Some(id))
            }
            _ => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_has_the_agreed_shape() {
        let key = generate_key();
        assert!(key.starts_with("mh_"));
        assert_eq!(key.len(), 35);
        assert!(key[3..].chars().all(|c| c.is_ascii_alphanumeric()));
        assert_ne!(key, generate_key());
    }

    #[test]
    fn only_the_hash_is_stored() {
        let mut storage = Storage::in_memory().unwrap();
        let (record, key) = storage.create_api_key("agent").unwrap();
        assert_eq!(record.prefix, &key[..7]);
        let stored: String = storage
            .conn
            .query_row(
                "SELECT key_hash FROM api_keys WHERE id = ?1",
                [record.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stored, hash_key(&key));
        assert_ne!(stored, key);
        let everything: String = storage
            .conn
            .query_row(
                "SELECT name || prefix || key_hash FROM api_keys",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(!everything.contains(&key));
    }

    #[test]
    fn an_enabled_key_is_accepted_and_its_use_is_recorded() {
        let mut storage = Storage::in_memory().unwrap();
        let (record, key) = storage.create_api_key("agent").unwrap();
        assert_eq!(storage.list_api_keys().unwrap()[0].last_used_at, None);
        assert_eq!(storage.verify_api_key(&key).unwrap(), Some(record.id));
        assert!(storage.list_api_keys().unwrap()[0].last_used_at.is_some());
    }

    #[test]
    fn disabled_deleted_and_unknown_keys_are_refused() {
        let mut storage = Storage::in_memory().unwrap();
        let (record, key) = storage.create_api_key("agent").unwrap();
        assert!(storage.set_api_key_disabled(record.id, true).unwrap());
        assert_eq!(storage.verify_api_key(&key).unwrap(), None);
        // a refused key is not counted as used
        assert_eq!(storage.list_api_keys().unwrap()[0].last_used_at, None);
        assert!(storage.set_api_key_disabled(record.id, false).unwrap());
        assert_eq!(storage.verify_api_key(&key).unwrap(), Some(record.id));
        assert_eq!(storage.verify_api_key("mh_wrong").unwrap(), None);
        assert_eq!(storage.verify_api_key("").unwrap(), None);
        assert!(storage.delete_api_key(record.id).unwrap());
        assert_eq!(storage.verify_api_key(&key).unwrap(), None);
        assert!(!storage.delete_api_key(record.id).unwrap());
        assert!(!storage.set_api_key_disabled(record.id, true).unwrap());
    }
}
