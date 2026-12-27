use crate::db::{now_ms, Database};
use crate::models::BackupResult;
use rusqlite::{backup::Backup, Connection, Result};
use std::fs;
use std::path::Path;
use std::time::Duration;

/// Creates an online SQLite backup, verifies it with `PRAGMA integrity_check`,
/// atomically moves it into place, and ONLY deletes older backups beyond `keep_count`
/// AFTER the new backup has passed verification.
pub fn create_verified_backup<P: AsRef<Path>>(
    db: &Database,
    backup_dir: P,
    keep_count: usize,
) -> Result<BackupResult> {
    let dir = backup_dir.as_ref();
    fs::create_dir_all(dir).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;

    let ts = now_ms();
    let final_name = format!("linote-backup-{}.db", ts);
    let tmp_path = dir.join(format!("{}.tmp", final_name));
    let final_path = dir.join(&final_name);

    {
        let mut dst = Connection::open(&tmp_path)?;
        let backup = Backup::new(&db.conn, &mut dst)?;
        backup.run_to_completion(100, Duration::from_millis(5), None)?;
    }

    // Verify backup integrity before replacing or pruning anything
    let integrity_msg: String = {
        let verify_conn = Connection::open(&tmp_path)?;
        verify_conn.query_row("PRAGMA integrity_check;", [], |row| row.get(0))?
    };

    if integrity_msg.to_lowercase() != "ok" {
        let _ = fs::remove_file(&tmp_path);
        return Err(rusqlite::Error::InvalidParameterName(format!(
            "Backup integrity_check gagal: {}",
            integrity_msg
        )));
    }

    fs::rename(&tmp_path, &final_path)
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;

    let byte_size = fs::metadata(&final_path).map(|m| m.len()).unwrap_or(0);

    // Prune older backups ONLY after the new backup is verified and finalized
    let mut existing: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            name.starts_with("linote-backup-") && name.ends_with(".db")
        })
        .collect();

    existing.sort_by_key(|e| e.file_name());
    let mut pruned_count = 0usize;
    if keep_count > 0 && existing.len() > keep_count {
        let to_remove = existing.len() - keep_count;
        for entry in existing.into_iter().take(to_remove) {
            if fs::remove_file(entry.path()).is_ok() {
                pruned_count += 1;
            }
        }
    }

    Ok(BackupResult {
        file_name: final_name,
        file_path: final_path.to_string_lossy().to_string(),
        byte_size,
        integrity_ok: true,
        pruned_count,
        created_at: ts,
    })
}
