use rusqlite::{Connection, Result as SqlResult};

pub fn initialize_schema(conn: &Connection) -> SqlResult<()> {
    // Enable foreign keys
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;

    // Root domains table
    conn.execute(
        "CREATE TABLE IF NOT EXISTS root_domains (
            root_domain TEXT PRIMARY KEY,
            pool TEXT NOT NULL CHECK(pool IN ('entry', 'transit', 'exit')),
            prefix TEXT,
            note TEXT,
            color TEXT CHECK(color IS NULL OR color IN ('normal', 'yellow', 'red')),
            reason TEXT,
            pooled INTEGER NOT NULL DEFAULT 0 CHECK(pooled IN (0, 1))
        )",
        [],
    )?;

    // Index for pool queries
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_root_domains_pool ON root_domains(pool)",
        [],
    )?;

    // URLs table
    conn.execute(
        "CREATE TABLE IF NOT EXISTS urls (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            link TEXT NOT NULL,
            note TEXT,
            entry_domain TEXT NOT NULL,
            transit_layers INTEGER NOT NULL DEFAULT 2 CHECK(transit_layers >= 0),
            exit_mode TEXT NOT NULL DEFAULT 'direct' CHECK(exit_mode IN ('direct', 'nested')),
            transit_page_override TEXT NOT NULL DEFAULT 'follow' CHECK(transit_page_override IN ('follow', 'on', 'off')),
            exit_page_override TEXT NOT NULL DEFAULT 'follow' CHECK(exit_page_override IN ('follow', 'on', 'off'))
        )",
        [],
    )?;

    // Short code mapping table
    conn.execute(
        "CREATE TABLE IF NOT EXISTS short_codes (
            entry_host TEXT NOT NULL,
            short_code TEXT NOT NULL,
            url_id INTEGER NOT NULL,
            PRIMARY KEY (entry_host, short_code),
            FOREIGN KEY (url_id) REFERENCES urls(id) ON DELETE CASCADE
        )",
        [],
    )?;

    // Categories table
    conn.execute(
        "CREATE TABLE IF NOT EXISTS categories (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL UNIQUE,
            note TEXT
        )",
        [],
    )?;

    // Many-to-many relationship between URLs and categories
    conn.execute(
        "CREATE TABLE IF NOT EXISTS url_categories (
            url_id INTEGER NOT NULL,
            category_id INTEGER NOT NULL,
            PRIMARY KEY (url_id, category_id),
            FOREIGN KEY (url_id) REFERENCES urls(id) ON DELETE CASCADE,
            FOREIGN KEY (category_id) REFERENCES categories(id) ON DELETE CASCADE
        )",
        [],
    )?;

    // Global switches table (single row)
    conn.execute(
        "CREATE TABLE IF NOT EXISTS switches (
            id INTEGER PRIMARY KEY CHECK(id = 1),
            dispatch INTEGER NOT NULL DEFAULT 0 CHECK(dispatch IN (0, 1)),
            transit_page INTEGER NOT NULL DEFAULT 1 CHECK(transit_page IN (0, 1)),
            exit_page INTEGER NOT NULL DEFAULT 1 CHECK(exit_page IN (0, 1))
        )",
        [],
    )?;

    // Insert default switches if not exists
    conn.execute(
        "INSERT OR IGNORE INTO switches (id, dispatch, transit_page, exit_page) VALUES (1, 0, 1, 1)",
        [],
    )?;

    Ok(())
}
