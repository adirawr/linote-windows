use crate::db::{compute_sha256_hex, new_uuid, now_ms, Database};
use crate::models::{
    Block, BlockInput, CreateNotebookInput, CreatePageInput, CreateSectionInput, DbStats,
    Notebook, PageFull, PageMeta, SavePageDeltaInput, SavePageInput, SearchHit, Section,
    VersionSnapshot, WorkspaceTree,
};
use rusqlite::{params, Result, Transaction};

pub const MAX_VERSIONS_PER_PAGE: i64 = 30;

fn parse_tags_json(raw: &str) -> Vec<String> {
    serde_json::from_str(raw).unwrap_or_default()
}

fn serialize_tags(tags: &[String]) -> String {
    serde_json::to_string(tags).unwrap_or_else(|_| "[]".to_string())
}

fn compute_page_hash(title: &str, blocks: &[BlockInput]) -> String {
    let mut buf = String::new();
    buf.push_str(title);
    buf.push('\n');
    for b in blocks {
        buf.push_str(&b.block_type);
        buf.push('|');
        buf.push_str(if b.checked.unwrap_or(false) { "1" } else { "0" });
        buf.push('|');
        buf.push_str(&b.plain_text);
        buf.push('|');
        buf.push_str(&b.content_json);
        buf.push('\n');
    }
    compute_sha256_hex(&buf)
}

fn update_fts_for_page_tx(tx: &Transaction<'_>, page_id: &str) -> Result<()> {
    tx.execute("DELETE FROM pages_fts WHERE page_id = ?1;", [page_id])?;

    let row: Option<(String, String, i64, i64, Option<i64>)> = tx
        .query_row(
            "SELECT title, tags_json, locked, trashed, deleted_at FROM pages WHERE id = ?1;",
            [page_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .ok();

    let Some((title, tags_json, locked, trashed, deleted_at)) = row else {
        return Ok(());
    };

    // Security rule (Section 4.3): Locked, trashed, or deleted pages MUST NEVER be indexed in plaintext FTS5.
    if locked != 0 || trashed != 0 || deleted_at.is_some() {
        return Ok(());
    }

    let mut stmt = tx.prepare(
        "SELECT plain_text, tags_json FROM blocks WHERE page_id = ?1 ORDER BY sort_order ASC;",
    )?;
    let pairs: Vec<(String, String)> = stmt
        .query_map([page_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<Result<Vec<_>>>()?;
    let mut texts = Vec::with_capacity(pairs.len());
    let mut all_tags = parse_tags_json(&tags_json);
    for (pt, btags) in pairs {
        texts.push(pt);
        for t in parse_tags_json(&btags) {
            if !all_tags.contains(&t) {
                all_tags.push(t);
            }
        }
    }
    let body = texts.join("\n");
    let tags_str = all_tags.join(" ");

    tx.execute(
        "INSERT INTO pages_fts (page_id, title, body, tags) VALUES (?1, ?2, ?3, ?4);",
        params![page_id, title, body, tags_str],
    )?;

    Ok(())
}

fn snapshot_current_page_tx(
    tx: &Transaction<'_>,
    page_id: &str,
    reason: &str,
) -> Result<Option<VersionSnapshot>> {
    let page_row: Option<(String, String)> = tx
        .query_row(
            "SELECT title, content_hash FROM pages WHERE id = ?1;",
            [page_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok();

    let Some((title, content_hash)) = page_row else {
        return Ok(None);
    };

    let mut stmt = tx.prepare(
        "SELECT id, block_type, content_json, plain_text, checked, tags_json, unknown_fields_json
         FROM blocks WHERE page_id = ?1 ORDER BY sort_order ASC;",
    )?;

    let blocks: Vec<BlockInput> = stmt
        .query_map([page_id], |r| {
            let tags_raw: String = r.get(5)?;
            Ok(BlockInput {
                id: Some(r.get(0)?),
                block_type: r.get(1)?,
                content_json: r.get(2)?,
                plain_text: r.get(3)?,
                checked: Some(r.get::<_, i64>(4)? != 0),
                tags: Some(parse_tags_json(&tags_raw)),
                unknown_fields_json: r.get(6)?,
            })
        })?
        .collect::<Result<Vec<_>>>()?;

    let blocks_json = serde_json::to_string(&blocks).unwrap_or_else(|_| "[]".to_string());
    let snap = VersionSnapshot {
        id: new_uuid(),
        page_id: page_id.to_string(),
        title,
        blocks_json,
        content_hash,
        reason: reason.to_string(),
        created_at: now_ms(),
    };

    tx.execute(
        "INSERT INTO version_history (id, page_id, title, blocks_json, content_hash, reason, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7);",
        params![
            &snap.id,
            &snap.page_id,
            &snap.title,
            &snap.blocks_json,
            &snap.content_hash,
            &snap.reason,
            snap.created_at
        ],
    )?;

    // Keep at most MAX_VERSIONS_PER_PAGE snapshots per page
    tx.execute(
        "DELETE FROM version_history
         WHERE page_id = ?1 AND (reason LIKE 'auto%') = ?3 AND id NOT IN (
             SELECT id FROM version_history WHERE page_id = ?1 AND (reason LIKE 'auto%') = ?3 ORDER BY created_at DESC LIMIT ?2
         );",
        params![page_id, MAX_VERSIONS_PER_PAGE, reason.starts_with("auto")],
    )?;

    Ok(Some(snap))
}

pub fn create_notebook(db: &Database, input: CreateNotebookInput) -> Result<Notebook> {
    let now = now_ms();
    let id = input.id.unwrap_or_else(new_uuid);
    let color = input.color.unwrap_or_else(|| "#7D6EC7".to_string());
    let sort_order: i64 = db.conn.query_row(
        "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM notebooks WHERE deleted_at IS NULL;",
        [],
        |r| r.get(0),
    )?;

    db.conn.execute(
        "INSERT INTO notebooks (id, name, color, sort_order, is_default, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, 0, ?5, ?5);",
        params![&id, &input.name, &color, sort_order, now],
    )?;

    Ok(Notebook {
        id,
        name: input.name,
        color,
        sort_order,
        is_default: false,
        created_at: now,
        updated_at: now,
        deleted_at: None,
        unknown_fields_json: None,
    })
}

pub fn create_section(db: &Database, input: CreateSectionInput) -> Result<Section> {
    let now = now_ms();
    let id = input.id.unwrap_or_else(new_uuid);
    let color = input.color.unwrap_or_else(|| "#7D6EC7".to_string());
    let sort_order: i64 = db.conn.query_row(
        "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM sections WHERE notebook_id = ?1 AND deleted_at IS NULL;",
        [&input.notebook_id],
        |r| r.get(0),
    )?;

    db.conn.execute(
        "INSERT INTO sections (id, notebook_id, section_group_id, name, color, sort_order, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7);",
        params![
            &id,
            &input.notebook_id,
            &input.section_group_id,
            &input.name,
            &color,
            sort_order,
            now
        ],
    )?;

    Ok(Section {
        id,
        notebook_id: input.notebook_id,
        section_group_id: input.section_group_id,
        name: input.name,
        color,
        sort_order,
        created_at: now,
        updated_at: now,
        deleted_at: None,
    })
}

pub fn create_page(db: &Database, input: CreatePageInput) -> Result<PageFull> {
    let now = now_ms();
    let page_id = input.id.unwrap_or_else(new_uuid);
    let locked = input.locked.unwrap_or(false);
    let blocks_input = input.blocks.unwrap_or_default();
    let content_hash = compute_page_hash(&input.title, &blocks_input);

    let tx = db.conn.unchecked_transaction()?;
    let sort_order: i64 = tx.query_row(
        "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM pages WHERE section_id = ?1 AND trashed = 0;",
        [&input.section_id],
        |r| r.get(0),
    )?;

    tx.execute(
        "INSERT INTO pages (
            id, section_id, parent_page_id, title, title_manual, paper, tags_json,
            pinned, favorite, archived, locked, enc_json, trashed, sort_order,
            revision, content_hash, device_id, created_at, updated_at, unknown_fields_json
         ) VALUES (?1, ?2, ?3, ?4, 1, 'plain', '[]', 0, 0, 0, ?5, ?6, 0, ?7, 1, ?8, ?9, ?10, ?10, ?11);",
        params![
            &page_id,
            &input.section_id,
            &input.parent_page_id,
            &input.title,
            if locked { 1 } else { 0 },
            &input.enc_json,
            sort_order,
            &content_hash,
            &db.device_id,
            now,
            &input.unknown_fields_json
        ],
    )?;

    for (idx, b) in blocks_input.iter().enumerate() {
        let bid = b.id.clone().unwrap_or_else(new_uuid);
        let tags_json = serialize_tags(b.tags.as_deref().unwrap_or(&[]));
        tx.execute(
            "INSERT INTO blocks (id, page_id, block_type, content_json, plain_text, checked, tags_json, sort_order, created_at, updated_at, unknown_fields_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9, ?10);",
            params![
                &bid,
                &page_id,
                &b.block_type,
                &b.content_json,
                &b.plain_text,
                if b.checked.unwrap_or(false) { 1 } else { 0 },
                &tags_json,
                idx as i64,
                now,
                &b.unknown_fields_json
            ],
        )?;
    }

    update_fts_for_page_tx(&tx, &page_id)?;
    tx.commit()?;

    get_page_full(db, &page_id)
}

pub fn save_page(db: &Database, input: SavePageInput) -> Result<PageFull> {
    let page_id = input.page_id.clone();
    save_page_meta(db, input)?;
    get_page_full(db, &page_id)
}

pub fn save_page_meta(db: &Database, input: SavePageInput) -> Result<PageMeta> {
    save_page_meta_opts(db, input, false)
}

pub fn save_page_meta_opts(db: &Database, input: SavePageInput, defer_fts: bool) -> Result<PageMeta> {
    let now = now_ms();
    let content_hash = compute_page_hash(&input.title, &input.blocks);

    let tx = db.conn.unchecked_transaction()?;

    // Versi otomatis: tiap 5 menit, atau sebelum isi berkurang banyak
    if !input.create_version.unwrap_or(false) {
        let (last, old_len): (i64, i64) = tx.query_row(
            "SELECT COALESCE((SELECT MAX(created_at) FROM version_history WHERE page_id = ?1), 0),
                    COALESCE((SELECT SUM(LENGTH(plain_text)) FROM blocks WHERE page_id = ?1), 0);",
            [&input.page_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let new_len: i64 = input.blocks.iter().map(|b| b.plain_text.chars().count() as i64).sum();
        if old_len > 0 && (now - last > 300_000 || old_len - new_len > 200) {
            snapshot_current_page_tx(&tx, &input.page_id, "auto")?;
        }
    }

    // Snapshot previous state when explicitly requested (e.g., manual save / crash recovery / significant edit)
    if input.create_version.unwrap_or(false) {
        let reason = input
            .version_reason
            .as_deref()
            .unwrap_or("manual");
        let _ = snapshot_current_page_tx(&tx, &input.page_id, reason)?;
    }

    let (old_tags, old_pinned, old_pinned_at, old_locked, old_title_manual, old_rev): (
        String,
        i64,
        Option<i64>,
        i64,
        i64,
        i64,
    ) = tx.query_row(
        "SELECT tags_json, pinned, pinned_at, locked, title_manual, revision FROM pages WHERE id = ?1;",
        [&input.page_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
    )?;

    let new_tags = match &input.tags {
        Some(t) => serialize_tags(t),
        None => old_tags,
    };
    let new_pinned = input.pinned.map(|b| if b { 1 } else { 0 }).unwrap_or(old_pinned);
    let new_pinned_at = if new_pinned == 1 && old_pinned == 0 {
        Some(now)
    } else if new_pinned == 0 {
        None
    } else {
        old_pinned_at
    };
    let new_locked = input.locked.map(|b| if b { 1 } else { 0 }).unwrap_or(old_locked);
    let new_title_manual = input
        .title_manual
        .map(|b| if b { 1 } else { 0 })
        .unwrap_or(old_title_manual);

    // Note: unknown_fields_json and enc_json are NEVER overwritten or stripped here.
    tx.execute(
        "UPDATE pages
         SET title = ?2, title_manual = ?3, tags_json = ?4, pinned = ?5, pinned_at = ?6,
             locked = ?7, revision = ?8, content_hash = ?9, device_id = ?10, updated_at = ?11
         WHERE id = ?1;",
        params![
            &input.page_id,
            &input.title,
            new_title_manual,
            &new_tags,
            new_pinned,
            new_pinned_at,
            new_locked,
            old_rev + 1,
            &content_hash,
            &db.device_id,
            now
        ],
    )?;

    // Hanya blok yang berubah yang ditulis
    let mut old: std::collections::HashMap<String, (String, String, String, i64, String, i64)> = tx
        .prepare("SELECT id, block_type, content_json, plain_text, checked, tags_json, sort_order FROM blocks WHERE page_id = ?1;")?
        .query_map([&input.page_id], |r| {
            Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))
        })?
        .collect::<Result<_>>()?;
    let mut seen = std::collections::HashSet::new();
    {
        let mut insert = tx.prepare(
            "INSERT INTO blocks (id, page_id, block_type, content_json, plain_text, checked, tags_json, sort_order, created_at, updated_at, unknown_fields_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9, ?10);",
        )?;
        let mut update = tx.prepare(
            "UPDATE blocks SET block_type = ?3, content_json = ?4, plain_text = ?5, checked = ?6, tags_json = ?7,
                    sort_order = ?8, updated_at = ?9, unknown_fields_json = COALESCE(?10, unknown_fields_json)
             WHERE id = ?1 AND page_id = ?2;",
        )?;
        for (idx, b) in input.blocks.iter().enumerate() {
            let mut bid = b.id.clone().unwrap_or_else(new_uuid);
            if !seen.insert(bid.clone()) {
                bid = new_uuid();
            }
            let tags_json = serialize_tags(b.tags.as_deref().unwrap_or(&[]));
            let checked = i64::from(b.checked.unwrap_or(false));
            let row = params![&bid, &input.page_id, &b.block_type, &b.content_json, &b.plain_text,
                checked, &tags_json, idx as i64, now, &b.unknown_fields_json];
            match old.remove(&bid) {
                Some(o) => {
                    let same = o.0 == b.block_type && o.1 == b.content_json && o.2 == b.plain_text
                        && o.3 == checked && o.4 == tags_json && o.5 == idx as i64
                        && b.unknown_fields_json.is_none();
                    if !same {
                        update.execute(row)?;
                    }
                }
                None => {
                    insert.execute(row)?;
                }
            }
        }
        let mut delete = tx.prepare("DELETE FROM blocks WHERE id = ?1;")?;
        for id in old.keys() {
            delete.execute([id])?;
        }
    }

    // Clear dirty recovery draft once atomically saved
    tx.execute(
        "DELETE FROM recovery_journal WHERE page_id = ?1;",
        [&input.page_id],
    )?;

    if !defer_fts {
        update_fts_for_page_tx(&tx, &input.page_id)?;
    }
    tx.commit()?;

    get_page_meta(db, &input.page_id)
}

/// O(changed_blocks) incremental save for large pages when only existing blocks were edited.
/// Avoids serializing and diffing tens of thousands of unchanged blocks on every keystroke pause.
pub fn save_page_delta(db: &Database, input: SavePageDeltaInput) -> Result<PageMeta> {
    let now = now_ms();
    let tx = db.conn.unchecked_transaction()?;

    // Explicit snapshot (e.g. auto_open on first edit) OR periodic 5-minute auto-version check
    if input.create_version.unwrap_or(false) {
        let reason = input.version_reason.as_deref().unwrap_or("auto_open");
        let _ = snapshot_current_page_tx(&tx, &input.page_id, reason)?;
    } else {
        let last_ver: i64 = tx.query_row(
            "SELECT COALESCE(MAX(created_at), 0) FROM version_history WHERE page_id = ?1;",
            [&input.page_id],
            |r| r.get(0),
        )?;
        if now - last_ver > 300_000 {
            let has_content: i64 = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM blocks WHERE page_id = ?1 AND LENGTH(plain_text) > 0);",
                [&input.page_id],
                |r| r.get(0),
            )?;
            if has_content != 0 {
                snapshot_current_page_tx(&tx, &input.page_id, "auto")?;
            }
        }
    }

    let (old_pinned, old_pinned_at, old_locked, old_title_manual, old_rev): (
        i64,
        Option<i64>,
        i64,
        i64,
        i64,
    ) = tx.query_row(
        "SELECT pinned, pinned_at, locked, title_manual, revision FROM pages WHERE id = ?1;",
        [&input.page_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    )?;

    let new_pinned = input.pinned.map(|b| if b { 1 } else { 0 }).unwrap_or(old_pinned);
    let new_pinned_at = if new_pinned == 1 && old_pinned == 0 {
        Some(now)
    } else if new_pinned == 0 {
        None
    } else {
        old_pinned_at
    };
    let new_locked = input.locked.map(|b| if b { 1 } else { 0 }).unwrap_or(old_locked);
    let new_title_manual = input
        .title_manual
        .map(|b| if b { 1 } else { 0 })
        .unwrap_or(old_title_manual);

    {
        let mut update = tx.prepare(
            "UPDATE blocks
             SET block_type = ?3, content_json = ?4, plain_text = ?5, checked = ?6, tags_json = ?7, updated_at = ?8
             WHERE id = ?1 AND page_id = ?2;",
        )?;
        for b in &input.updated_blocks {
            let tags_json = serialize_tags(b.tags.as_deref().unwrap_or(&[]));
            let checked = i64::from(b.checked.unwrap_or(false));
            let changed = update.execute(params![
                &b.id,
                &input.page_id,
                &b.block_type,
                &b.content_json,
                &b.plain_text,
                checked,
                &tags_json,
                now
            ])?;
            if changed == 0 {
                // Block does not exist yet in DB; caller should fall back to full save_page
                return Err(rusqlite::Error::QueryReturnedNoRows);
            }
        }
    }

    let delta_hash = compute_sha256_hex(&format!("delta:{}:{}:{}", input.page_id, old_rev + 1, now));
    tx.execute(
        "UPDATE pages
         SET title = ?2, title_manual = ?3, pinned = ?4, pinned_at = ?5,
             locked = ?6, revision = ?7, content_hash = ?8, device_id = ?9, updated_at = ?10
         WHERE id = ?1;",
        params![
            &input.page_id,
            &input.title,
            new_title_manual,
            new_pinned,
            new_pinned_at,
            new_locked,
            old_rev + 1,
            &delta_hash,
            &db.device_id,
            now
        ],
    )?;

    tx.execute(
        "DELETE FROM recovery_journal WHERE page_id = ?1;",
        [&input.page_id],
    )?;

    if !input.defer_fts.unwrap_or(false) {
        update_fts_for_page_tx(&tx, &input.page_id)?;
    }
    tx.commit()?;

    get_page_meta(db, &input.page_id)
}

/// Refreshes the FTS5 index for a single page (used after deferred large-page saves).
pub fn reindex_page_fts(db: &Database, page_id: &str) -> Result<()> {
    let tx = db.conn.unchecked_transaction()?;
    update_fts_for_page_tx(&tx, page_id)?;
    tx.commit()
}

pub fn get_page_meta(db: &Database, page_id: &str) -> Result<PageMeta> {
    db.conn.query_row(
        "SELECT
            p.id, p.section_id, p.parent_page_id, p.title, p.title_manual, p.color, p.paper,
            p.tags_json, p.pinned, p.pinned_at, p.favorite, p.archived, p.locked, p.enc_json,
            p.trashed, p.trashed_at, p.sort_order, p.revision, p.content_hash, p.device_id,
            p.created_at, p.updated_at, p.deleted_at, p.unknown_fields_json,
            (SELECT COUNT(*) FROM blocks b WHERE b.page_id = p.id AND b.block_type = 'checklist'),
            (SELECT COUNT(*) FROM blocks b WHERE b.page_id = p.id AND b.block_type = 'checklist' AND b.checked = 1)
         FROM pages p
         WHERE p.id = ?1;",
        [page_id],
        |r| {
            let tags_raw: String = r.get(7)?;
            Ok(PageMeta {
                id: r.get(0)?,
                section_id: r.get(1)?,
                parent_page_id: r.get(2)?,
                title: r.get(3)?,
                title_manual: r.get::<_, i64>(4)? != 0,
                color: r.get(5)?,
                paper: r.get(6)?,
                tags: parse_tags_json(&tags_raw),
                pinned: r.get::<_, i64>(8)? != 0,
                pinned_at: r.get(9)?,
                favorite: r.get::<_, i64>(10)? != 0,
                archived: r.get::<_, i64>(11)? != 0,
                locked: r.get::<_, i64>(12)? != 0,
                enc_json: r.get(13)?,
                trashed: r.get::<_, i64>(14)? != 0,
                trashed_at: r.get(15)?,
                sort_order: r.get(16)?,
                revision: r.get(17)?,
                content_hash: r.get(18)?,
                device_id: r.get(19)?,
                created_at: r.get(20)?,
                updated_at: r.get(21)?,
                deleted_at: r.get(22)?,
                unknown_fields_json: r.get(23)?,
                checklist_total: r.get(24)?,
                checklist_done: r.get(25)?,
            })
        },
    )
}

pub fn get_page_full(db: &Database, page_id: &str) -> Result<PageFull> {
    let meta = get_page_meta(db, page_id)?;
    let mut stmt = db.conn.prepare(
        "SELECT id, page_id, block_type, content_json, plain_text, checked, tags_json, sort_order, created_at, updated_at, unknown_fields_json
         FROM blocks WHERE page_id = ?1 ORDER BY sort_order ASC;",
    )?;
    let blocks = stmt
        .query_map([page_id], |r| {
            let tags_raw: String = r.get(6)?;
            Ok(Block {
                id: r.get(0)?,
                page_id: r.get(1)?,
                block_type: r.get(2)?,
                content_json: r.get(3)?,
                plain_text: r.get(4)?,
                checked: r.get::<_, i64>(5)? != 0,
                tags: parse_tags_json(&tags_raw),
                sort_order: r.get(7)?,
                created_at: r.get(8)?,
                updated_at: r.get(9)?,
                unknown_fields_json: r.get(10)?,
            })
        })?
        .collect::<Result<Vec<_>>>()?;

    Ok(PageFull { meta, blocks })
}

pub fn list_versions(db: &Database, page_id: &str) -> Result<Vec<VersionSnapshot>> {
    let mut stmt = db.conn.prepare(
        "SELECT id, page_id, title, blocks_json, content_hash, reason, created_at
         FROM version_history WHERE page_id = ?1 ORDER BY created_at DESC;",
    )?;
    let rows = stmt
        .query_map([page_id], |r| {
            Ok(VersionSnapshot {
                id: r.get(0)?,
                page_id: r.get(1)?,
                title: r.get(2)?,
                blocks_json: r.get(3)?,
                content_hash: r.get(4)?,
                reason: r.get(5)?,
                created_at: r.get(6)?,
            })
        })?
        .collect::<Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn restore_version(db: &Database, page_id: &str, version_id: &str) -> Result<PageFull> {
    let snap: VersionSnapshot = db.conn.query_row(
        "SELECT id, page_id, title, blocks_json, content_hash, reason, created_at
         FROM version_history WHERE id = ?1 AND page_id = ?2;",
        params![version_id, page_id],
        |r| {
            Ok(VersionSnapshot {
                id: r.get(0)?,
                page_id: r.get(1)?,
                title: r.get(2)?,
                blocks_json: r.get(3)?,
                content_hash: r.get(4)?,
                reason: r.get(5)?,
                created_at: r.get(6)?,
            })
        },
    )?;

    let blocks: Vec<BlockInput> = serde_json::from_str(&snap.blocks_json)
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;

    save_page(
        db,
        SavePageInput {
            page_id: page_id.to_string(),
            title: snap.title,
            title_manual: None,
            tags: None,
            pinned: None,
            locked: None,
            blocks,
            create_version: Some(true),
            version_reason: Some("before_restore".to_string()),
        },
    )
}

pub fn trash_page(db: &Database, page_id: &str) -> Result<()> {
    let now = now_ms();
    let tx = db.conn.unchecked_transaction()?;
    tx.execute(
        "UPDATE pages SET trashed = 1, trashed_at = ?2, updated_at = ?2 WHERE id = ?1;",
        params![page_id, now],
    )?;
    update_fts_for_page_tx(&tx, page_id)?;
    tx.commit()
}

pub fn restore_trashed_page(db: &Database, page_id: &str) -> Result<()> {
    let now = now_ms();
    let tx = db.conn.unchecked_transaction()?;
    tx.execute(
        "UPDATE pages SET trashed = 0, trashed_at = NULL, updated_at = ?2 WHERE id = ?1;",
        params![page_id, now],
    )?;
    tx.execute(
        "UPDATE sections SET deleted_at = NULL WHERE id = (SELECT section_id FROM pages WHERE id = ?1);",
        [page_id],
    )?;
    tx.execute(
        "UPDATE notebooks SET deleted_at = NULL WHERE id = (SELECT s.notebook_id FROM sections s JOIN pages p ON p.section_id = s.id WHERE p.id = ?1);",
        [page_id],
    )?;
    update_fts_for_page_tx(&tx, page_id)?;
    tx.commit()
}

/// Ubah nama, hapus (lewat Trash), pindah, dan urutkan notebook, section, atau halaman.
pub fn manage_item(db: &Database, kind: &str, id: &str, action: &str, value: &str) -> Result<()> {
    let invalid = || rusqlite::Error::InvalidParameterName(format!("{kind}/{action} tidak valid"));
    let (table, scope) = match kind {
        "notebook" => ("notebooks", "deleted_at IS NULL AND ?1 IS NOT NULL"),
        "section" => ("sections", "deleted_at IS NULL AND notebook_id = (SELECT notebook_id FROM sections WHERE id = ?1)"),
        "page" => ("pages", "trashed = 0 AND (section_id, pinned) = (SELECT section_id, pinned FROM pages WHERE id = ?1)"),
        _ => return Err(invalid()),
    };
    let now = now_ms();
    let tx = db.conn.unchecked_transaction()?;
    match action {
        "rename" if !value.trim().is_empty() => {
            let col = if kind == "page" { "title_manual = 1, title" } else { "name" };
            tx.execute(&format!("UPDATE {table} SET {col} = ?2, updated_at = ?3 WHERE id = ?1;"), params![id, value.trim(), now])?;
            if kind == "page" {
                update_fts_for_page_tx(&tx, id)?;
            }
        }
        "delete" => {
            let filter = match kind {
                "notebook" => "section_id IN (SELECT id FROM sections WHERE notebook_id = ?1)",
                "section" => "section_id = ?1",
                _ => "id = ?1",
            };
            let ids: Vec<String> = tx
                .prepare(&format!("SELECT id FROM pages WHERE trashed = 0 AND {filter};"))?
                .query_map([id], |r| r.get(0))?
                .collect::<Result<_>>()?;
            for pid in ids {
                tx.execute("UPDATE pages SET trashed = 1, trashed_at = ?2, updated_at = ?2 WHERE id = ?1;", params![pid, now])?;
                update_fts_for_page_tx(&tx, &pid)?;
            }
            if kind == "notebook" {
                tx.execute("UPDATE sections SET deleted_at = ?2 WHERE notebook_id = ?1 AND deleted_at IS NULL;", params![id, now])?;
            }
            if kind != "page" {
                tx.execute(&format!("UPDATE {table} SET deleted_at = ?2 WHERE id = ?1;"), params![id, now])?;
            }
        }
        "move" if kind == "page" => {
            let n = tx.execute(
                "UPDATE pages SET section_id = ?2, updated_at = ?3,
                    sort_order = (SELECT COALESCE(MAX(sort_order), -1) + 1 FROM pages WHERE section_id = ?2)
                 WHERE id = ?1 AND EXISTS (SELECT 1 FROM sections WHERE id = ?2 AND deleted_at IS NULL);",
                params![id, value, now],
            )?;
            if n == 0 {
                return Err(invalid());
            }
        }
        "up" | "down" => {
            // Halaman tampil dari sort_order terbesar, yang lain dari terkecil
            let dir = if kind == "page" { "DESC" } else { "ASC" };
            let mut ids: Vec<String> = tx
                .prepare(&format!("SELECT id FROM {table} WHERE {scope} ORDER BY sort_order {dir}, created_at {dir};"))?
                .query_map([id], |r| r.get(0))?
                .collect::<Result<_>>()?;
            let i = ids.iter().position(|x| x == id).ok_or_else(invalid)?;
            let j = if action == "up" { i.saturating_sub(1) } else { (i + 1).min(ids.len() - 1) };
            ids.swap(i, j);
            let len = ids.len();
            for (pos, x) in ids.iter().enumerate() {
                let order = if kind == "page" { len - 1 - pos } else { pos };
                tx.execute(&format!("UPDATE {table} SET sort_order = ?2 WHERE id = ?1;"), params![x, order as i64])?;
            }
        }
        _ => return Err(invalid()),
    }
    tx.commit()
}

pub fn delete_page_permanently(db: &Database, page_id: &str) -> Result<()> {
    let now = now_ms();
    let tx = db.conn.unchecked_transaction()?;
    tx.execute("DELETE FROM pages_fts WHERE page_id = ?1;", [page_id])?;
    tx.execute(
        "DELETE FROM recovery_journal WHERE page_id = ?1;",
        [page_id],
    )?;
    tx.execute("DELETE FROM pages WHERE id = ?1;", [page_id])?;
    tx.execute(
        "INSERT OR REPLACE INTO tombstones (entity_type, entity_id, deleted_at, device_id)
         VALUES ('page', ?1, ?2, ?3);",
        params![page_id, now, &db.device_id],
    )?;
    tx.commit()
}

pub fn search_pages_fts(db: &Database, query: &str, limit: i64) -> Result<Vec<SearchHit>> {
    let mut hits = search_pages_prefix(db, query, limit).unwrap_or_default();
    let q = query.trim();
    if q.chars().count() < 3 {
        return Ok(hits);
    }
    let like = format!("%{}%", q.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
    let mut stmt = db.conn.prepare(
        "SELECT p.id, p.section_id, s.notebook_id, p.title,
                COALESCE((SELECT substr(b.plain_text, max(1, instr(lower(b.plain_text), lower(?2)) - 20), 60)
                          FROM blocks b WHERE b.page_id = p.id AND b.plain_text LIKE ?1 ESCAPE '\\' LIMIT 1), ''),
                p.updated_at
         FROM pages p JOIN sections s ON s.id = p.section_id
         WHERE p.trashed = 0 AND p.locked = 0 AND p.deleted_at IS NULL
           AND (p.title LIKE ?1 ESCAPE '\\' OR EXISTS (SELECT 1 FROM blocks b WHERE b.page_id = p.id AND b.plain_text LIKE ?1 ESCAPE '\\'))
         ORDER BY p.updated_at DESC LIMIT ?3;",
    )?;
    let more = stmt.query_map(params![like, q, limit], |r| {
        Ok(SearchHit {
            page_id: r.get(0)?,
            section_id: r.get(1)?,
            notebook_id: r.get(2)?,
            title: r.get(3)?,
            snippet: r.get(4)?,
            updated_at: r.get(5)?,
        })
    })?;
    for hit in more {
        let hit = hit?;
        if (hits.len() as i64) < limit && !hits.iter().any(|h| h.page_id == hit.page_id) {
            hits.push(hit);
        }
    }
    Ok(hits)
}

fn search_pages_prefix(db: &Database, query: &str, limit: i64) -> Result<Vec<SearchHit>> {
    let cleaned_tokens: Vec<String> = query
        .split_whitespace()
        .map(|tok| tok.replace('"', ""))
        .filter(|tok| !tok.is_empty())
        .map(|tok| format!("\"{}\"*", tok))
        .collect();

    if cleaned_tokens.is_empty() {
        return Ok(Vec::new());
    }

    let match_expr = cleaned_tokens.join(" AND ");
    let mut stmt = db.conn.prepare(
        "SELECT
            p.id, p.section_id, s.notebook_id, p.title,
            snippet(pages_fts, 2, '[', ']', '...', 14),
            p.updated_at
         FROM pages_fts
         JOIN pages p ON p.id = pages_fts.page_id
         JOIN sections s ON s.id = p.section_id
         WHERE pages_fts MATCH ?1 AND p.trashed = 0 AND p.locked = 0 AND p.deleted_at IS NULL
         ORDER BY bm25(pages_fts) ASC, p.updated_at DESC
         LIMIT ?2;",
    )?;

    let rows = stmt
        .query_map(params![match_expr, limit], |r| {
            Ok(SearchHit {
                page_id: r.get(0)?,
                section_id: r.get(1)?,
                notebook_id: r.get(2)?,
                title: r.get(3)?,
                snippet: r.get::<_, Option<String>>(4)?.unwrap_or_default(),
                updated_at: r.get(5)?,
            })
        })?
        .collect::<Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn get_db_stats(db: &Database) -> Result<DbStats> {
    let journal_mode = db.journal_mode()?;
    let schema_version = db.schema_version()?;
    let notebooks: i64 = db.conn.query_row(
        "SELECT COUNT(*) FROM notebooks WHERE deleted_at IS NULL;",
        [],
        |r| r.get(0),
    )?;
    let sections: i64 = db.conn.query_row(
        "SELECT COUNT(*) FROM sections WHERE deleted_at IS NULL;",
        [],
        |r| r.get(0),
    )?;
    let pages_active: i64 = db.conn.query_row(
        "SELECT COUNT(*) FROM pages WHERE trashed = 0 AND deleted_at IS NULL;",
        [],
        |r| r.get(0),
    )?;
    let pages_trashed: i64 = db.conn.query_row(
        "SELECT COUNT(*) FROM pages WHERE trashed = 1 AND deleted_at IS NULL;",
        [],
        |r| r.get(0),
    )?;
    let blocks: i64 = db
        .conn
        .query_row("SELECT COUNT(*) FROM blocks;", [], |r| r.get(0))?;
    let versions: i64 =
        db.conn
            .query_row("SELECT COUNT(*) FROM version_history;", [], |r| r.get(0))?;
    let db_bytes = std::fs::metadata(&db.path).map(|m| m.len()).unwrap_or(0);

    Ok(DbStats {
        db_path: db.path.to_string_lossy().to_string(),
        journal_mode,
        schema_version,
        notebooks,
        sections,
        pages_active,
        pages_trashed,
        blocks,
        versions,
        db_bytes,
    })
}

pub fn get_workspace_tree(db: &Database) -> Result<WorkspaceTree> {
    let mut nb_stmt = db.conn.prepare(
        "SELECT id, name, color, sort_order, is_default, created_at, updated_at, deleted_at, unknown_fields_json
         FROM notebooks WHERE deleted_at IS NULL ORDER BY sort_order ASC;",
    )?;
    let notebooks = nb_stmt
        .query_map([], |r| {
            Ok(Notebook {
                id: r.get(0)?,
                name: r.get(1)?,
                color: r.get(2)?,
                sort_order: r.get(3)?,
                is_default: r.get::<_, i64>(4)? != 0,
                created_at: r.get(5)?,
                updated_at: r.get(6)?,
                deleted_at: r.get(7)?,
                unknown_fields_json: r.get(8)?,
            })
        })?
        .collect::<Result<Vec<_>>>()?;

    let mut sec_stmt = db.conn.prepare(
        "SELECT id, notebook_id, section_group_id, name, color, sort_order, created_at, updated_at, deleted_at
         FROM sections WHERE deleted_at IS NULL ORDER BY sort_order ASC;",
    )?;
    let sections = sec_stmt
        .query_map([], |r| {
            Ok(Section {
                id: r.get(0)?,
                notebook_id: r.get(1)?,
                section_group_id: r.get(2)?,
                name: r.get(3)?,
                color: r.get(4)?,
                sort_order: r.get(5)?,
                created_at: r.get(6)?,
                updated_at: r.get(7)?,
                deleted_at: r.get(8)?,
            })
        })?
        .collect::<Result<Vec<_>>>()?;

    let mut page_stmt = db.conn.prepare(
        "SELECT
            p.id, p.section_id, p.parent_page_id, p.title, p.title_manual, p.color, p.paper,
            p.tags_json, p.pinned, p.pinned_at, p.favorite, p.archived, p.locked, p.enc_json,
            p.trashed, p.trashed_at, p.sort_order, p.revision, p.content_hash, p.device_id,
            p.created_at, p.updated_at, p.deleted_at, p.unknown_fields_json,
            (SELECT COUNT(*) FROM blocks b WHERE b.page_id = p.id AND b.block_type = 'checklist'),
            (SELECT COUNT(*) FROM blocks b WHERE b.page_id = p.id AND b.block_type = 'checklist' AND b.checked = 1)
         FROM pages p
         WHERE p.deleted_at IS NULL
         ORDER BY p.pinned DESC, p.sort_order DESC, p.created_at DESC;",
    )?;

    let all_pages = page_stmt
        .query_map([], |r| {
            let tags_raw: String = r.get(7)?;
            Ok(PageMeta {
                id: r.get(0)?,
                section_id: r.get(1)?,
                parent_page_id: r.get(2)?,
                title: r.get(3)?,
                title_manual: r.get::<_, i64>(4)? != 0,
                color: r.get(5)?,
                paper: r.get(6)?,
                tags: parse_tags_json(&tags_raw),
                pinned: r.get::<_, i64>(8)? != 0,
                pinned_at: r.get(9)?,
                favorite: r.get::<_, i64>(10)? != 0,
                archived: r.get::<_, i64>(11)? != 0,
                locked: r.get::<_, i64>(12)? != 0,
                enc_json: r.get(13)?,
                trashed: r.get::<_, i64>(14)? != 0,
                trashed_at: r.get(15)?,
                sort_order: r.get(16)?,
                revision: r.get(17)?,
                content_hash: r.get(18)?,
                device_id: r.get(19)?,
                created_at: r.get(20)?,
                updated_at: r.get(21)?,
                deleted_at: r.get(22)?,
                unknown_fields_json: r.get(23)?,
                checklist_total: r.get(24)?,
                checklist_done: r.get(25)?,
            })
        })?
        .collect::<Result<Vec<_>>>()?;

    let mut pages = Vec::new();
    let mut trashed_pages = Vec::new();
    for p in all_pages {
        if p.trashed {
            trashed_pages.push(p);
        } else {
            pages.push(p);
        }
    }

    let stats = get_db_stats(db)?;

    Ok(WorkspaceTree {
        notebooks,
        sections,
        pages,
        trashed_pages,
        stats,
    })
}

pub fn seed_starter_data_if_empty(db: &Database) -> Result<()> {
    let nb_count: i64 = db
        .conn
        .query_row("SELECT COUNT(*) FROM notebooks;", [], |r| r.get(0))?;
    if nb_count > 0 {
        return Ok(());
    }

    let nb1 = create_notebook(
        db,
        CreateNotebookInput {
            id: None,
            name: "Catatan Pribadi".to_string(),
            color: Some("#7D6EC7".to_string()),
        },
    )?;

    let sec_work = create_section(
        db,
        CreateSectionInput {
            id: None,
            notebook_id: nb1.id.clone(),
            section_group_id: None,
            name: "Pekerjaan".to_string(),
            color: Some("#7D6EC7".to_string()),
        },
    )?;

    let _sec_personal = create_section(
        db,
        CreateSectionInput {
            id: None,
            notebook_id: nb1.id.clone(),
            section_group_id: None,
            name: "Personal".to_string(),
            color: Some("#68997B".to_string()),
        },
    )?;

    let _ = create_page(
        db,
        CreatePageInput {
            id: None,
            section_id: sec_work.id.clone(),
            parent_page_id: None,
            title: "Selamat Datang di Linote Windows (Milestone 1)".to_string(),
            locked: Some(false),
            enc_json: None,
            unknown_fields_json: None,
            blocks: Some(vec![
                BlockInput {
                    id: None,
                    block_type: "paragraph".to_string(),
                    content_json: "{}".to_string(),
                    plain_text: "Semua yang kamu ketik di sini langsung tersimpan otomatis ke database SQLite lokal (mode WAL + FTS5) paling lambat 600 ms setelah berhenti mengetik.".to_string(),
                    checked: Some(false),
                    tags: Some(vec![]),
                    unknown_fields_json: None,
                },
                BlockInput {
                    id: None,
                    block_type: "checklist".to_string(),
                    content_json: "{}".to_string(),
                    plain_text: "Coba ubah teks ini, lalu tutup dan buka lagi aplikasinya — data tetap utuh".to_string(),
                    checked: Some(false),
                    tags: Some(vec!["todo".to_string()]),
                    unknown_fields_json: None,
                },
                BlockInput {
                    id: None,
                    block_type: "checklist".to_string(),
                    content_json: "{}".to_string(),
                    plain_text: "Coba klik Simpan Versi atau Backup Lokal di pojok kanan atas".to_string(),
                    checked: Some(true),
                    tags: Some(vec!["todo".to_string()]),
                    unknown_fields_json: None,
                },
            ]),
        },
    )?;

    Ok(())
}
