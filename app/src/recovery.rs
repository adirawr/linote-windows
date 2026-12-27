use crate::db::{now_ms, Database};
use crate::models::{BlockInput, RecoveryCheckResult, RecoveryDraft, SavePageInput};
use crate::storage;
use rusqlite::{params, Result};

/// Marks that an app session is running (clean_shutdown = "0").
/// Must be called AFTER `check_crash_recovery` on startup.
pub fn mark_session_active(db: &Database) -> Result<()> {
    db.conn.execute(
        "INSERT OR REPLACE INTO app_meta (key, value) VALUES ('clean_shutdown', '0');",
        [],
    )?;
    db.conn.execute(
        "INSERT OR REPLACE INTO app_meta (key, value) VALUES ('last_session_id', ?1);",
        [&db.session_id],
    )?;
    Ok(())
}

/// Marks a graceful app exit (clean_shutdown = "1").
pub fn mark_clean_shutdown(db: &Database) -> Result<()> {
    db.conn.execute(
        "INSERT OR REPLACE INTO app_meta (key, value) VALUES ('clean_shutdown', '1');",
        [],
    )?;
    Ok(())
}

/// Saves an uncommitted dirty draft to `recovery_journal` so crashes / power loss
/// never lose typed edits even before a full debounced save completes.
pub fn save_recovery_draft(
    db: &Database,
    page_id: &str,
    title: &str,
    blocks: &[BlockInput],
) -> Result<()> {
    let blocks_json = serde_json::to_string(blocks).unwrap_or_else(|_| "[]".to_string());
    db.conn.execute(
        "INSERT OR REPLACE INTO recovery_journal (page_id, title, blocks_json, updated_at, app_session_id)
         VALUES (?1, ?2, ?3, ?4, ?5);",
        params![page_id, title, blocks_json, now_ms(), &db.session_id],
    )?;
    Ok(())
}

/// Clears recovery journal entry once the page is atomically committed to `pages`/`blocks`.
pub fn clear_recovery_draft(db: &Database, page_id: &str) -> Result<()> {
    db.conn.execute(
        "DELETE FROM recovery_journal WHERE page_id = ?1;",
        [page_id],
    )?;
    Ok(())
}

/// Checks if the previous run ended unexpectedly and returns any uncommitted drafts.
pub fn check_crash_recovery(db: &Database) -> Result<RecoveryCheckResult> {
    let clean_flag: Option<String> = db
        .conn
        .query_row(
            "SELECT value FROM app_meta WHERE key = 'clean_shutdown';",
            [],
            |row| row.get(0),
        )
        .ok();

    let unclean_shutdown = matches!(clean_flag.as_deref(), Some("0"));

    let mut stmt = db.conn.prepare(
        "SELECT page_id, title, blocks_json, updated_at, app_session_id
         FROM recovery_journal
         ORDER BY updated_at DESC;",
    )?;

    let drafts = stmt
        .query_map([], |row| {
            Ok(RecoveryDraft {
                page_id: row.get(0)?,
                title: row.get(1)?,
                blocks_json: row.get(2)?,
                updated_at: row.get(3)?,
                app_session_id: row.get(4)?,
            })
        })?
        .collect::<Result<Vec<_>>>()?;

    Ok(RecoveryCheckResult {
        unclean_shutdown,
        drafts,
    })
}

/// Restores a recovery draft atomically into the target page (preserving a version snapshot first)
/// and clears the draft from `recovery_journal`.
pub fn restore_recovery_draft(db: &Database, page_id: &str) -> Result<bool> {
    let draft: Option<RecoveryDraft> = db
        .conn
        .query_row(
            "SELECT page_id, title, blocks_json, updated_at, app_session_id
             FROM recovery_journal WHERE page_id = ?1;",
            [page_id],
            |row| {
                Ok(RecoveryDraft {
                    page_id: row.get(0)?,
                    title: row.get(1)?,
                    blocks_json: row.get(2)?,
                    updated_at: row.get(3)?,
                    app_session_id: row.get(4)?,
                })
            },
        )
        .ok();

    let Some(draft) = draft else {
        return Ok(false);
    };

    let blocks: Vec<BlockInput> =
        serde_json::from_str(&draft.blocks_json)
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;

    storage::save_page(
        db,
        SavePageInput {
            page_id: draft.page_id.clone(),
            title: draft.title,
            title_manual: None,
            tags: None,
            pinned: None,
            locked: None,
            blocks,
            create_version: Some(true),
            version_reason: Some("crash_recovery".to_string()),
        },
    )?;

    clear_recovery_draft(db, page_id)?;
    Ok(true)
}

pub fn discard_recovery_draft(db: &Database, page_id: &str) -> Result<()> {
    clear_recovery_draft(db, page_id)
}
