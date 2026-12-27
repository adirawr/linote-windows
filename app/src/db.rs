use rusqlite::{Connection, Result};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

pub const CURRENT_SCHEMA_VERSION: i64 = 1;

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn new_uuid() -> String {
    Uuid::new_v4().to_string()
}

pub fn compute_sha256_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    let digest = hasher.finalize();
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{:02x}", b);
    }
    out
}

pub struct Database {
    pub conn: Connection,
    pub path: PathBuf,
    pub device_id: String,
    pub session_id: String,
}

impl Database {
    pub fn open<P: AsRef<Path>>(db_path: P) -> Result<Self> {
        let path = db_path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        let conn = Connection::open(&path)?;
        configure_pragmas(&conn)?;
        run_migrations(&conn)?;

        let device_id = ensure_meta_value(&conn, "device_id", &format!("win_{}", new_uuid()))?;
        let session_id = new_uuid();

        Ok(Self {
            conn,
            path,
            device_id,
            session_id,
        })
    }

    pub fn journal_mode(&self) -> Result<String> {
        self.conn
            .query_row("PRAGMA journal_mode;", [], |row| row.get(0))
    }

    pub fn schema_version(&self) -> Result<i64> {
        self.conn.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations;",
            [],
            |row| row.get(0),
        )
    }
}

pub fn configure_pragmas(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "
        PRAGMA journal_mode = WAL;
        PRAGMA synchronous = NORMAL;
        PRAGMA foreign_keys = ON;
        PRAGMA busy_timeout = 5000;
        PRAGMA temp_store = MEMORY;
        ",
    )?;
    Ok(())
}

pub fn ensure_meta_value(conn: &Connection, key: &str, default_value: &str) -> Result<String> {
    let existing: Option<String> = conn
        .query_row(
            "SELECT value FROM app_meta WHERE key = ?1;",
            [key],
            |row| row.get(0),
        )
        .ok();
    if let Some(val) = existing {
        return Ok(val);
    }
    conn.execute(
        "INSERT OR REPLACE INTO app_meta (key, value) VALUES (?1, ?2);",
        [key, default_value],
    )?;
    Ok(default_value.to_string())
}

pub fn run_migrations(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY,
            applied_at INTEGER NOT NULL
        );
        ",
    )?;

    let current: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations;",
        [],
        |row| row.get(0),
    )?;

    if current < 1 {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS app_meta (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS notebooks (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                color TEXT NOT NULL DEFAULT '#7D6EC7',
                sort_order INTEGER NOT NULL DEFAULT 0,
                is_default INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL,
                deleted_at INTEGER,
                unknown_fields_json TEXT
            );

            CREATE TABLE IF NOT EXISTS section_groups (
                id TEXT PRIMARY KEY,
                notebook_id TEXT NOT NULL,
                name TEXT NOT NULL,
                sort_order INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL,
                deleted_at INTEGER,
                FOREIGN KEY (notebook_id) REFERENCES notebooks(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS sections (
                id TEXT PRIMARY KEY,
                notebook_id TEXT NOT NULL,
                section_group_id TEXT,
                name TEXT NOT NULL,
                color TEXT NOT NULL DEFAULT '#7D6EC7',
                sort_order INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL,
                deleted_at INTEGER,
                FOREIGN KEY (notebook_id) REFERENCES notebooks(id) ON DELETE CASCADE,
                FOREIGN KEY (section_group_id) REFERENCES section_groups(id) ON DELETE SET NULL
            );

            CREATE TABLE IF NOT EXISTS pages (
                id TEXT PRIMARY KEY,
                section_id TEXT NOT NULL,
                parent_page_id TEXT,
                title TEXT NOT NULL DEFAULT '',
                title_manual INTEGER NOT NULL DEFAULT 0,
                color TEXT,
                paper TEXT NOT NULL DEFAULT 'plain',
                tags_json TEXT NOT NULL DEFAULT '[]',
                pinned INTEGER NOT NULL DEFAULT 0,
                pinned_at INTEGER,
                favorite INTEGER NOT NULL DEFAULT 0,
                archived INTEGER NOT NULL DEFAULT 0,
                locked INTEGER NOT NULL DEFAULT 0,
                enc_json TEXT,
                trashed INTEGER NOT NULL DEFAULT 0,
                trashed_at INTEGER,
                sort_order INTEGER NOT NULL DEFAULT 0,
                revision INTEGER NOT NULL DEFAULT 1,
                content_hash TEXT NOT NULL DEFAULT '',
                device_id TEXT NOT NULL DEFAULT '',
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL,
                deleted_at INTEGER,
                unknown_fields_json TEXT,
                FOREIGN KEY (section_id) REFERENCES sections(id) ON DELETE CASCADE,
                FOREIGN KEY (parent_page_id) REFERENCES pages(id) ON DELETE SET NULL
            );

            CREATE TABLE IF NOT EXISTS blocks (
                id TEXT PRIMARY KEY,
                page_id TEXT NOT NULL,
                block_type TEXT NOT NULL DEFAULT 'paragraph',
                content_json TEXT NOT NULL DEFAULT '{}',
                plain_text TEXT NOT NULL DEFAULT '',
                checked INTEGER NOT NULL DEFAULT 0,
                tags_json TEXT NOT NULL DEFAULT '[]',
                sort_order INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL,
                unknown_fields_json TEXT,
                FOREIGN KEY (page_id) REFERENCES pages(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS attachments (
                id TEXT PRIMARY KEY,
                page_id TEXT NOT NULL,
                file_name TEXT NOT NULL,
                mime_type TEXT NOT NULL,
                byte_size INTEGER NOT NULL DEFAULT 0,
                sha256 TEXT NOT NULL DEFAULT '',
                rel_path TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                FOREIGN KEY (page_id) REFERENCES pages(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS version_history (
                id TEXT PRIMARY KEY,
                page_id TEXT NOT NULL,
                title TEXT NOT NULL,
                blocks_json TEXT NOT NULL,
                content_hash TEXT NOT NULL,
                reason TEXT NOT NULL DEFAULT 'manual',
                created_at INTEGER NOT NULL,
                FOREIGN KEY (page_id) REFERENCES pages(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS recovery_journal (
                page_id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                blocks_json TEXT NOT NULL,
                updated_at INTEGER NOT NULL,
                app_session_id TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS tombstones (
                entity_type TEXT NOT NULL,
                entity_id TEXT NOT NULL,
                deleted_at INTEGER NOT NULL,
                device_id TEXT NOT NULL,
                PRIMARY KEY (entity_type, entity_id)
            );

            CREATE INDEX IF NOT EXISTS idx_sections_notebook ON sections(notebook_id, sort_order);
            CREATE INDEX IF NOT EXISTS idx_pages_section ON pages(section_id, trashed, pinned DESC, updated_at DESC);
            CREATE INDEX IF NOT EXISTS idx_blocks_page_order ON blocks(page_id, sort_order);
            CREATE INDEX IF NOT EXISTS idx_versions_page_time ON version_history(page_id, created_at DESC);

            CREATE VIRTUAL TABLE IF NOT EXISTS pages_fts USING fts5(
                page_id UNINDEXED,
                title,
                body,
                tags,
                tokenize='unicode61'
            );
            ",
        )?;

        tx.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2);",
            rusqlite::params![CURRENT_SCHEMA_VERSION, now_ms()],
        )?;
        tx.commit()?;
    }

    Ok(())
}
