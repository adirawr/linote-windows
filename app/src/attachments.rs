use crate::db::{new_uuid, now_ms, Database};
use crate::models::{AttachmentDataResult, AttachmentMeta, SaveAttachmentInput};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use rusqlite::{params, Result};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('.');
    if trimmed.is_empty() {
        "lampiran.bin".to_string()
    } else if trimmed.len() > 80 {
        trimmed[trimmed.len() - 80..].to_string()
    } else {
        trimmed.to_string()
    }
}

fn sha256_bytes_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{:02x}", b);
    }
    out
}

/// Saves an image or file attachment to disk under `attachments_dir/<page_id>/`
/// and stores only metadata in SQLite (never base64 bloat inside blocks).
pub fn save_attachment<P: AsRef<Path>>(
    db: &Database,
    attachments_dir: P,
    input: SaveAttachmentInput,
) -> Result<AttachmentMeta> {
    let bytes = BASE64
        .decode(input.data_base64.trim())
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;

    let sha256 = sha256_bytes_hex(&bytes);
    let byte_size = bytes.len() as i64;

    // Deduplicate identical attachment on the same page
    let existing: Option<AttachmentMeta> = db
        .conn
        .query_row(
            "SELECT id, page_id, file_name, mime_type, byte_size, sha256, rel_path, created_at
             FROM attachments WHERE page_id = ?1 AND sha256 = ?2 LIMIT 1;",
            params![&input.page_id, &sha256],
            |r| {
                Ok(AttachmentMeta {
                    id: r.get(0)?,
                    page_id: r.get(1)?,
                    file_name: r.get(2)?,
                    mime_type: r.get(3)?,
                    byte_size: r.get(4)?,
                    sha256: r.get(5)?,
                    rel_path: r.get(6)?,
                    created_at: r.get(7)?,
                })
            },
        )
        .ok();

    if let Some(meta) = existing {
        let abs = attachments_dir.as_ref().join(&meta.rel_path);
        if abs.exists() {
            return Ok(meta);
        }
    }

    let safe_name = sanitize_filename(&input.file_name);
    let safe_page = sanitize_filename(&input.page_id);
    let prefix = &sha256[..16];
    let rel_path = format!("{}/{}_{}", safe_page, prefix, safe_name);
    let abs_path = attachments_dir.as_ref().join(&rel_path);

    if let Some(parent) = abs_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    }

    // Atomic write via temp file + rename
    let tmp_path = abs_path.with_extension("tmp");
    fs::write(&tmp_path, &bytes)
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    fs::rename(&tmp_path, &abs_path)
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;

    let meta = AttachmentMeta {
        id: new_uuid(),
        page_id: input.page_id,
        file_name: safe_name,
        mime_type: input.mime_type,
        byte_size,
        sha256,
        rel_path,
        created_at: now_ms(),
    };

    db.conn.execute(
        "INSERT INTO attachments (id, page_id, file_name, mime_type, byte_size, sha256, rel_path, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8);",
        params![
            &meta.id,
            &meta.page_id,
            &meta.file_name,
            &meta.mime_type,
            meta.byte_size,
            &meta.sha256,
            &meta.rel_path,
            meta.created_at
        ],
    )?;

    Ok(meta)
}

pub fn read_attachment_data_url<P: AsRef<Path>>(
    db: &Database,
    attachments_dir: P,
    attachment_id: &str,
) -> Result<AttachmentDataResult> {
    let (file_name, mime_type, rel_path): (String, String, String) = db.conn.query_row(
        "SELECT file_name, mime_type, rel_path FROM attachments WHERE id = ?1;",
        [attachment_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;

    let abs_path = attachments_dir.as_ref().join(&rel_path);
    let bytes = fs::read(&abs_path)
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    let b64 = BASE64.encode(&bytes);
    let data_url = format!("data:{};base64,{}", mime_type, b64);

    Ok(AttachmentDataResult {
        id: attachment_id.to_string(),
        file_name,
        mime_type,
        data_url,
    })
}

pub fn list_page_attachments(db: &Database, page_id: &str) -> Result<Vec<AttachmentMeta>> {
    let mut stmt = db.conn.prepare(
        "SELECT id, page_id, file_name, mime_type, byte_size, sha256, rel_path, created_at
         FROM attachments WHERE page_id = ?1 ORDER BY created_at DESC;",
    )?;
    let rows = stmt
        .query_map([page_id], |r| {
            Ok(AttachmentMeta {
                id: r.get(0)?,
                page_id: r.get(1)?,
                file_name: r.get(2)?,
                mime_type: r.get(3)?,
                byte_size: r.get(4)?,
                sha256: r.get(5)?,
                rel_path: r.get(6)?,
                created_at: r.get(7)?,
            })
        })?
        .collect::<Result<Vec<_>>>()?;
    Ok(rows)
}
