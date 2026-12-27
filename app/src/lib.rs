pub mod attachments;
pub mod backup;
pub mod db;
pub mod models;
pub mod recovery;
pub mod storage;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use crate::models::{
        BlockInput, CreateNotebookInput, CreatePageInput, CreateSectionInput, SavePageInput,
    };
    use std::path::PathBuf;

    fn temp_db_path(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("linote_m1_test_{}_{}", name, db::new_uuid()));
        let _ = std::fs::create_dir_all(&dir);
        dir.join("linote.db")
    }

    fn make_block(btype: &str, text: &str, checked: bool) -> BlockInput {
        BlockInput {
            id: None,
            block_type: btype.to_string(),
            content_json: "{}".to_string(),
            plain_text: text.to_string(),
            checked: Some(checked),
            tags: Some(vec![]),
            unknown_fields_json: None,
        }
    }

    #[test]
    fn test_restore_backup_brings_back_data() {
        let path = temp_db_path("restore");
        let mut db = Database::open(&path).unwrap();
        storage::seed_starter_data_if_empty(&db).unwrap();
        let dir = path.parent().unwrap().join("backups");
        let page = storage::get_workspace_tree(&db).unwrap().pages[0].clone();
        let made = backup::create_verified_backup(&db, &dir, 10).unwrap();
        storage::manage_item(&db, "page", &page.id, "rename", "Judul baru").unwrap();
        backup::restore_backup(&mut db, &dir, &made.file_name).unwrap();
        assert_eq!(storage::get_page_meta(&db, &page.id).unwrap().title, page.title);
        assert_eq!(backup::list_backups(&dir).len(), 2);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    #[ignore]
    fn bench_save_10k_blocks() {
        let path = temp_db_path("bench");
        let db = Database::open(&path).unwrap();
        storage::seed_starter_data_if_empty(&db).unwrap();
        let page = storage::get_workspace_tree(&db).unwrap().pages[0].id.clone();
        let mut blocks: Vec<BlockInput> = (0..10_000).map(|i| {
            let mut b = make_block("paragraph", "lima puluh delapan karakter teks contoh untuk satu baris", false);
            b.id = Some(format!("b{i}"));
            b
        }).collect();
        for label in ["awal", "ubah 1 blok"] {
            let input = SavePageInput {
                page_id: page.clone(), title: "t".into(), title_manual: None, tags: None, pinned: None,
                locked: None, blocks: blocks.clone(), create_version: None, version_reason: None,
            };
            let t = std::time::Instant::now();
            storage::save_page_meta(&db, input).unwrap();
            println!("{label}: {:?}", t.elapsed());
            blocks[5000].plain_text.push('x');
        }
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn test_delete_section_goes_to_trash_and_restores() {
        let path = temp_db_path("manage");
        let db = Database::open(&path).unwrap();
        storage::seed_starter_data_if_empty(&db).unwrap();
        let tree = storage::get_workspace_tree(&db).unwrap();
        let page = tree.pages[0].clone();
        let sections = tree.sections.len();
        storage::manage_item(&db, "section", &page.section_id, "up", "").unwrap();
        storage::manage_item(&db, "page", &page.id, "down", "").unwrap();
        storage::manage_item(&db, "section", &page.section_id, "delete", "").unwrap();
        assert_eq!(storage::get_workspace_tree(&db).unwrap().sections.len(), sections - 1);
        storage::restore_trashed_page(&db, &page.id).unwrap();
        assert_eq!(storage::get_workspace_tree(&db).unwrap().sections.len(), sections);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn test_duplicate_block_ids_are_saved() {
        let path = temp_db_path("dup");
        let db = Database::open(&path).unwrap();
        storage::seed_starter_data_if_empty(&db).unwrap();
        let page = storage::get_workspace_tree(&db).unwrap().pages[0].id.clone();
        let mut b = make_block("paragraph", "a", false);
        b.id = Some("sama".to_string());
        let saved = storage::save_page(&db, SavePageInput {
            page_id: page, title: "t".into(), title_manual: None, tags: None, pinned: None,
            locked: None, blocks: vec![b.clone(), b], create_version: None, version_reason: None,
        }).unwrap();
        assert_eq!(saved.blocks.len(), 2);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn test_wal_mode_and_migrations_idempotent() {
        let path = temp_db_path("wal");
        let database = Database::open(&path).expect("open db");
        assert_eq!(database.journal_mode().unwrap().to_lowercase(), "wal");
        assert_eq!(database.schema_version().unwrap(), db::CURRENT_SCHEMA_VERSION);
        drop(database);

        // Re-opening must be idempotent
        let reopened = Database::open(&path).expect("reopen db");
        assert_eq!(reopened.schema_version().unwrap(), db::CURRENT_SCHEMA_VERSION);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn test_crud_hierarchy_and_android_id_preservation() {
        let path = temp_db_path("android_id");
        let database = Database::open(&path).expect("open db");

        let nb = storage::create_notebook(
            &database,
            CreateNotebookInput {
                id: None,
                name: "Dari Android".to_string(),
                color: Some("#7D6EC7".to_string()),
            },
        )
        .unwrap();

        let sec = storage::create_section(
            &database,
            CreateSectionInput {
                id: None,
                notebook_id: nb.id.clone(),
                section_group_id: None,
                name: "Catatan Impor".to_string(),
                color: None,
            },
        )
        .unwrap();

        let page = storage::create_page(
            &database,
            CreatePageInput {
                id: Some("n_1735200000_android99".to_string()),
                section_id: sec.id.clone(),
                parent_page_id: None,
                title: "Catatan dari HP".to_string(),
                locked: Some(false),
                enc_json: Some("{\"v\":2,\"alg\":\"AES-256-GCM\"}".to_string()),
                unknown_fields_json: Some("{\"tgFiles\":[\"file_1\"]}".to_string()),
                blocks: Some(vec![make_block("paragraph", "Halo dari Android", false)]),
            },
        )
        .unwrap();

        assert_eq!(page.meta.id, "n_1735200000_android99");
        assert_eq!(
            page.meta.unknown_fields_json.as_deref(),
            Some("{\"tgFiles\":[\"file_1\"]}")
        );

        // Updating page MUST preserve Android ID, enc_json, and unknown_fields_json
        let updated = storage::save_page(
            &database,
            SavePageInput {
                page_id: page.meta.id.clone(),
                title: "Catatan dari HP (Diedit)".to_string(),
                title_manual: Some(true),
                tags: Some(vec!["android".to_string()]),
                pinned: Some(true),
                locked: None,
                blocks: vec![make_block("paragraph", "Isi diperbarui di Windows", false)],
                create_version: Some(false),
                version_reason: None,
            },
        )
        .unwrap();

        assert_eq!(updated.meta.id, "n_1735200000_android99");
        assert_eq!(updated.meta.revision, 2);
        assert_eq!(
            updated.meta.enc_json.as_deref(),
            Some("{\"v\":2,\"alg\":\"AES-256-GCM\"}")
        );
        assert_eq!(
            updated.meta.unknown_fields_json.as_deref(),
            Some("{\"tgFiles\":[\"file_1\"]}")
        );

        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn test_atomic_save_and_version_history_restore() {
        let path = temp_db_path("versions");
        let database = Database::open(&path).expect("open db");
        storage::seed_starter_data_if_empty(&database).unwrap();

        let tree = storage::get_workspace_tree(&database).unwrap();
        let page_id = tree.pages[0].id.clone();

        // Save v2 with snapshot of v1
        storage::save_page(
            &database,
            SavePageInput {
                page_id: page_id.clone(),
                title: "Judul Revisi Kedua".to_string(),
                title_manual: Some(true),
                tags: None,
                pinned: None,
                locked: None,
                blocks: vec![make_block("paragraph", "Konten revisi kedua", false)],
                create_version: Some(true),
                version_reason: Some("manual".to_string()),
            },
        )
        .unwrap();

        let versions = storage::list_versions(&database, &page_id).unwrap();
        assert_eq!(versions.len(), 1);
        assert_eq!(
            versions[0].title,
            "Selamat Datang di Linote Windows (Milestone 1)"
        );

        // Restore v1
        let restored = storage::restore_version(&database, &page_id, &versions[0].id).unwrap();
        assert_eq!(
            restored.meta.title,
            "Selamat Datang di Linote Windows (Milestone 1)"
        );
        assert_eq!(restored.blocks.len(), 3);

        // Safety snapshot of v2 was also saved before restore
        let versions_after = storage::list_versions(&database, &page_id).unwrap();
        assert_eq!(versions_after.len(), 2);

        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn test_trash_restore_and_permanent_delete_tombstone() {
        let path = temp_db_path("trash");
        let database = Database::open(&path).expect("open db");
        storage::seed_starter_data_if_empty(&database).unwrap();

        let tree = storage::get_workspace_tree(&database).unwrap();
        let page_id = tree.pages[0].id.clone();

        // Trash page -> hidden from active list & FTS5
        storage::trash_page(&database, &page_id).unwrap();
        let tree_trashed = storage::get_workspace_tree(&database).unwrap();
        assert_eq!(tree_trashed.pages.len(), 0);
        assert_eq!(tree_trashed.trashed_pages.len(), 1);
        assert!(storage::search_pages_fts(&database, "SQLite", 10)
            .unwrap()
            .is_empty());

        // Restore -> visible again & searchable
        storage::restore_trashed_page(&database, &page_id).unwrap();
        assert_eq!(
            storage::search_pages_fts(&database, "SQLite", 10)
                .unwrap()
                .len(),
            1
        );

        // Permanent delete -> tombstone recorded
        storage::delete_page_permanently(&database, &page_id).unwrap();
        let tomb_count: i64 = database
            .conn
            .query_row(
                "SELECT COUNT(*) FROM tombstones WHERE entity_type = 'page' AND entity_id = ?1;",
                [&page_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(tomb_count, 1);

        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn test_locked_note_excluded_from_fts5() {
        let path = temp_db_path("locked_fts");
        let database = Database::open(&path).expect("open db");
        storage::seed_starter_data_if_empty(&database).unwrap();
        let sec_id = storage::get_workspace_tree(&database).unwrap().sections[0]
            .id
            .clone();

        let secret_page = storage::create_page(
            &database,
            CreatePageInput {
                id: None,
                section_id: sec_id,
                parent_page_id: None,
                title: "Brankas Rahasia".to_string(),
                locked: Some(true),
                enc_json: Some("{\"ciphertext\":\"abc\"}".to_string()),
                unknown_fields_json: None,
                blocks: Some(vec![make_block(
                    "paragraph",
                    "KODE_RAHASIA_SUPER_998877",
                    false,
                )]),
            },
        )
        .unwrap();

        assert!(secret_page.meta.locked);
        let hits = storage::search_pages_fts(&database, "KODE_RAHASIA_SUPER_998877", 10).unwrap();
        assert!(
            hits.is_empty(),
            "Locked page plaintext MUST NEVER appear in FTS5 index"
        );

        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn test_crash_recovery_journal_restore_and_discard() {
        let path = temp_db_path("crash");
        let database = Database::open(&path).expect("open db");
        storage::seed_starter_data_if_empty(&database).unwrap();
        let page_id = storage::get_workspace_tree(&database).unwrap().pages[0]
            .id
            .clone();

        // Simulate active session + uncommitted dirty draft + crash (no mark_clean_shutdown)
        recovery::mark_session_active(&database).unwrap();
        recovery::save_recovery_draft(
            &database,
            &page_id,
            "Draft Sebelum Mati Listrik",
            &[make_block(
                "paragraph",
                "Teks penting yang belum sempat di-commit",
                false,
            )],
        )
        .unwrap();
        drop(database);

        // Next app launch detects unclean shutdown + 1 recovery draft
        let reopened = Database::open(&path).expect("reopen");
        let check = recovery::check_crash_recovery(&reopened).unwrap();
        assert!(check.unclean_shutdown);
        assert_eq!(check.drafts.len(), 1);
        assert_eq!(check.drafts[0].title, "Draft Sebelum Mati Listrik");

        // Restore draft atomically
        assert!(recovery::restore_recovery_draft(&reopened, &page_id).unwrap());
        let page = storage::get_page_full(&reopened, &page_id).unwrap();
        assert_eq!(page.meta.title, "Draft Sebelum Mati Listrik");
        assert_eq!(
            page.blocks[0].plain_text,
            "Teks penting yang belum sempat di-commit"
        );

        // Journal cleared and clean shutdown resets flag
        recovery::mark_clean_shutdown(&reopened).unwrap();
        let check2 = recovery::check_crash_recovery(&reopened).unwrap();
        assert!(!check2.unclean_shutdown);
        assert!(check2.drafts.is_empty());

        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn test_verified_backup_and_safe_rotation() {
        let path = temp_db_path("backup");
        let backup_dir = path.parent().unwrap().join("backups");
        let database = Database::open(&path).expect("open db");
        storage::seed_starter_data_if_empty(&database).unwrap();

        for _ in 0..4 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            let res = backup::create_verified_backup(&database, &backup_dir, 2).unwrap();
            assert!(res.integrity_ok);
            assert!(res.byte_size > 0);
        }

        let files: Vec<_> = std::fs::read_dir(&backup_dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".db"))
            .collect();
        assert_eq!(files.len(), 2);

        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn test_bulk_fts5_search_and_blocks() {
        let path = temp_db_path("bulk");
        let database = Database::open(&path).expect("open db");
        storage::seed_starter_data_if_empty(&database).unwrap();
        let sec_id = storage::get_workspace_tree(&database).unwrap().sections[0]
            .id
            .clone();

        for i in 0..50 {
            storage::create_page(
                &database,
                CreatePageInput {
                    id: None,
                    section_id: sec_id.clone(),
                    parent_page_id: None,
                    title: format!("Catatan Operasional #{}", i),
                    locked: Some(false),
                    enc_json: None,
                    unknown_fields_json: None,
                    blocks: Some(vec![make_block(
                        "paragraph",
                        &format!("Verifikasi instalasi ASTINET order LOP270{:03}", i),
                        false,
                    )]),
                },
            )
            .unwrap();
        }

        let hits = storage::search_pages_fts(&database, "LOP270042", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "Catatan Operasional #42");

        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn test_attachment_save_dedup_and_read() {
        let path = temp_db_path("attachments");
        let att_dir = path.parent().unwrap().join("attachments");
        let database = Database::open(&path).expect("open db");
        storage::seed_starter_data_if_empty(&database).unwrap();
        let page_id = storage::get_workspace_tree(&database).unwrap().pages[0]
            .id
            .clone();

        // 1x1 transparent PNG in base64
        let png_b64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=";
        let meta1 = attachments::save_attachment(
            &database,
            &att_dir,
            models::SaveAttachmentInput {
                page_id: page_id.clone(),
                file_name: "screenshot uji.png".to_string(),
                mime_type: "image/png".to_string(),
                data_base64: png_b64.to_string(),
            },
        )
        .unwrap();
        assert!(meta1.byte_size > 0);
        assert!(att_dir.join(&meta1.rel_path).exists());

        // Saving identical bytes on the same page deduplicates
        let meta2 = attachments::save_attachment(
            &database,
            &att_dir,
            models::SaveAttachmentInput {
                page_id: page_id.clone(),
                file_name: "copy.png".to_string(),
                mime_type: "image/png".to_string(),
                data_base64: png_b64.to_string(),
            },
        )
        .unwrap();
        assert_eq!(meta1.id, meta2.id);

        let data = attachments::read_attachment_data_url(&database, &att_dir, &meta1.id).unwrap();
        assert!(data.data_url.starts_with("data:image/png;base64,"));
        assert_eq!(
            attachments::list_page_attachments(&database, &page_id)
                .unwrap()
                .len(),
            1
        );

        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn test_rich_blocks_table_links_and_tags_roundtrip() {
        let path = temp_db_path("rich_m2");
        let database = Database::open(&path).expect("open db");
        storage::seed_starter_data_if_empty(&database).unwrap();
        let page_id = storage::get_workspace_tree(&database).unwrap().pages[0]
            .id
            .clone();

        let rich_blocks = vec![
            BlockInput {
                id: None,
                block_type: "h1".to_string(),
                content_json: r#"{"html":"<b>Rencana Migrasi</b>","align":"left"}"#.to_string(),
                plain_text: "Rencana Migrasi".to_string(),
                checked: Some(false),
                tags: Some(vec!["important".to_string()]),
                unknown_fields_json: None,
            },
            BlockInput {
                id: None,
                block_type: "table".to_string(),
                content_json: r#"{"colWidths":[180,220],"rows":[["Order","Status"],["LOP270999","Selesai"]]}"#.to_string(),
                plain_text: "Order Status LOP270999 Selesai".to_string(),
                checked: Some(false),
                tags: Some(vec![]),
                unknown_fields_json: None,
            },
            BlockInput {
                id: None,
                block_type: "paragraph".to_string(),
                content_json: serde_json::json!({"html": "Lihat <span data-note-link='n_android_1'>Catatan HP</span>"}).to_string(),
                plain_text: "Lihat Catatan HP".to_string(),
                checked: Some(false),
                tags: Some(vec!["question".to_string()]),
                unknown_fields_json: None,
            },
        ];

        let saved = storage::save_page(
            &database,
            SavePageInput {
                page_id: page_id.clone(),
                title: "Halaman Editor Kaya M2".to_string(),
                title_manual: Some(true),
                tags: Some(vec!["migrasi".to_string()]),
                pinned: Some(false),
                locked: Some(false),
                blocks: rich_blocks,
                create_version: Some(true),
                version_reason: Some("m2_test".to_string()),
            },
        )
        .unwrap();

        assert_eq!(saved.blocks.len(), 3);
        assert_eq!(saved.blocks[1].block_type, "table");
        assert!(saved.blocks[2].content_json.contains("data-note-link"));

        // Table cell text and block-level OneNote tags must be searchable in FTS5
        let hit_table = storage::search_pages_fts(&database, "LOP270999", 10).unwrap();
        assert_eq!(hit_table.len(), 1);
        let hit_tag = storage::search_pages_fts(&database, "important", 10).unwrap();
        assert_eq!(hit_tag.len(), 1);

        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn test_save_page_delta_and_deferred_fts() {
        let path = temp_db_path("delta_save");
        let database = Database::open(&path).expect("open db");
        storage::seed_starter_data_if_empty(&database).unwrap();
        let page_id = storage::get_workspace_tree(&database).unwrap().pages[0]
            .id
            .clone();
        let full = storage::get_page_full(&database, &page_id).unwrap();
        let first_id = full.blocks[0].id.clone();

        // Update only block 0 with deferred FTS
        let meta = storage::save_page_delta(
            &database,
            crate::models::SavePageDeltaInput {
                page_id: page_id.clone(),
                title: "Judul Delta".to_string(),
                title_manual: Some(true),
                pinned: None,
                locked: None,
                updated_blocks: vec![crate::models::BlockDeltaUpdate {
                    id: first_id.clone(),
                    block_type: "paragraph".to_string(),
                    content_json: r#"{"html":"KataUnikDelta987"}"#.to_string(),
                    plain_text: "KataUnikDelta987".to_string(),
                    checked: Some(false),
                    tags: Some(vec![]),
                }],
                defer_fts: Some(true),
                create_version: Some(true),
                version_reason: Some("auto_open".to_string()),
            },
        )
        .unwrap();
        assert_eq!(meta.title, "Judul Delta");

        // Block 0 updated, other blocks untouched
        let after = storage::get_page_full(&database, &page_id).unwrap();
        assert_eq!(after.blocks.len(), full.blocks.len());
        assert_eq!(after.blocks[0].plain_text, "KataUnikDelta987");
        assert_eq!(after.blocks[1].plain_text, full.blocks[1].plain_text);

        // Before reindex, deferred FTS does not yet have the new token; after reindex, it does
        storage::reindex_page_fts(&database, &page_id).unwrap();
        let hits = storage::search_pages_fts(&database, "KataUnikDelta987", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].page_id, page_id);

        // Unknown block ID must return an error so caller falls back to full save_page
        let err = storage::save_page_delta(
            &database,
            crate::models::SavePageDeltaInput {
                page_id: page_id.clone(),
                title: "Judul Delta".to_string(),
                title_manual: Some(true),
                pinned: None,
                locked: None,
                updated_blocks: vec![crate::models::BlockDeltaUpdate {
                    id: "non-existent-block-id".to_string(),
                    block_type: "paragraph".to_string(),
                    content_json: "{}".to_string(),
                    plain_text: "x".to_string(),
                    checked: Some(false),
                    tags: Some(vec![]),
                }],
                defer_fts: Some(true),
                create_version: None,
                version_reason: None,
            },
        );
        assert!(err.is_err());

        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
