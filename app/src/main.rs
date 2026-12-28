#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use linote_windows::attachments;
use linote_windows::backup;
use linote_windows::db::Database;
use linote_windows::models::{
    AttachmentDataResult, AttachmentMeta, BackupResult, BlockInput, CreateNotebookInput,
    CreatePageInput, CreateSectionInput, DbStats, Notebook, PageFull, RecoveryCheckResult,
    SaveAttachmentInput, SavePageDeltaInput, SavePageInput, SearchHit, Section, VersionSnapshot,
    WorkspaceTree,
};
use linote_windows::{recovery, storage};
use serde::Deserialize;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{Manager, State};

struct AppState {
    db: Mutex<Database>,
    backup_dir: PathBuf,
    attachments_dir: PathBuf,
    startup_recovery: Mutex<Option<RecoveryCheckResult>>,
}

#[derive(Debug, Deserialize)]
struct PageIdPayload {
    page_id: String,
}

#[derive(Debug, Deserialize)]
struct AttachmentIdPayload {
    attachment_id: String,
}

#[derive(Debug, Deserialize)]
struct RestoreVersionPayload {
    page_id: String,
    version_id: String,
}

#[derive(Debug, Deserialize)]
struct RecoveryDraftPayload {
    page_id: String,
    title: String,
    blocks: Vec<BlockInput>,
}

#[derive(Debug, Deserialize)]
struct ManagePayload {
    kind: String,
    id: String,
    action: String,
    value: String,
}

#[derive(serde::Serialize)]
struct SaveResult {
    meta: linote_windows::models::PageMeta,
}

#[derive(Debug, Deserialize)]
struct SearchPayload {
    query: String,
    limit: Option<i64>,
}

#[tauri::command(async)]
fn get_workspace_tree(state: State<'_, AppState>) -> Result<WorkspaceTree, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    storage::get_workspace_tree(&db).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn get_page(state: State<'_, AppState>, payload: PageIdPayload) -> Result<PageFull, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    storage::get_page_full(&db, &payload.page_id).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn create_notebook(
    state: State<'_, AppState>,
    payload: CreateNotebookInput,
) -> Result<Notebook, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    storage::create_notebook(&db, payload).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn create_section(
    state: State<'_, AppState>,
    payload: CreateSectionInput,
) -> Result<Section, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    storage::create_section(&db, payload).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn create_page(state: State<'_, AppState>, payload: CreatePageInput) -> Result<PageFull, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    storage::create_page(&db, payload).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn save_page(
    state: State<'_, AppState>,
    payload: SavePageInput,
    defer_fts: Option<bool>,
) -> Result<SaveResult, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    storage::save_page_meta_opts(&db, payload, defer_fts.unwrap_or(false))
        .map(|meta| SaveResult { meta })
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn save_page_delta(
    state: State<'_, AppState>,
    payload: SavePageDeltaInput,
) -> Result<SaveResult, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    storage::save_page_delta(&db, payload)
        .map(|meta| SaveResult { meta })
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn reindex_page_fts(state: State<'_, AppState>, payload: PageIdPayload) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    storage::reindex_page_fts(&db, &payload.page_id).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn save_recovery_draft(
    state: State<'_, AppState>,
    payload: RecoveryDraftPayload,
) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    recovery::save_recovery_draft(&db, &payload.page_id, &payload.title, &payload.blocks)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn get_startup_recovery(state: State<'_, AppState>) -> Result<RecoveryCheckResult, String> {
    let guard = state.startup_recovery.lock().map_err(|e| e.to_string())?;
    if let Some(ref res) = *guard {
        return Ok(res.clone());
    }
    let db = state.db.lock().map_err(|e| e.to_string())?;
    recovery::check_crash_recovery(&db).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn restore_recovery_draft(
    state: State<'_, AppState>,
    payload: PageIdPayload,
) -> Result<bool, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let ok = recovery::restore_recovery_draft(&db, &payload.page_id).map_err(|e| e.to_string())?;
    if let Ok(mut guard) = state.startup_recovery.lock() {
        *guard = None;
    }
    Ok(ok)
}

#[tauri::command(async)]
fn discard_recovery_draft(
    state: State<'_, AppState>,
    payload: PageIdPayload,
) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    recovery::discard_recovery_draft(&db, &payload.page_id).map_err(|e| e.to_string())?;
    if let Ok(mut guard) = state.startup_recovery.lock() {
        *guard = None;
    }
    Ok(())
}

#[tauri::command(async)]
fn list_versions(
    state: State<'_, AppState>,
    payload: PageIdPayload,
) -> Result<Vec<VersionSnapshot>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    storage::list_versions(&db, &payload.page_id).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn restore_version(
    state: State<'_, AppState>,
    payload: RestoreVersionPayload,
) -> Result<PageFull, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    storage::restore_version(&db, &payload.page_id, &payload.version_id).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn trash_page(state: State<'_, AppState>, payload: PageIdPayload) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    storage::trash_page(&db, &payload.page_id).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn restore_trashed_page(state: State<'_, AppState>, payload: PageIdPayload) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    storage::restore_trashed_page(&db, &payload.page_id).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn delete_page_permanently(
    state: State<'_, AppState>,
    payload: PageIdPayload,
) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    storage::delete_page_permanently(&db, &payload.page_id).map_err(|e| e.to_string())?;
    let id = &payload.page_id;
    if !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        let _ = std::fs::remove_dir_all(state.attachments_dir.join(id));
    }
    Ok(())
}

#[tauri::command(async)]
fn manage_item(state: State<'_, AppState>, payload: ManagePayload) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let p = payload;
    storage::manage_item(&db, &p.kind, &p.id, &p.action, &p.value).map_err(|e| e.to_string())
}

/// Simpan teks ke folder Downloads tanpa menimpa file yang sudah ada.
#[tauri::command(async)]
fn export_text(app: tauri::AppHandle, name: String, content: String, ext: Option<String>) -> Result<String, String> {
    use std::io::Write;
    let ext = match ext.as_deref() {
        Some(e @ ("md" | "html" | "mht" | "doc")) => e,
        _ => "txt",
    };
    let dir = app.path().download_dir().map_err(|e| e.to_string())?;
    let clean: String = name
        .chars()
        .map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .take(80)
        .collect();
    let stem = match clean.trim().trim_end_matches('.') {
        "" => "catatan",
        s => s,
    };
    for n in 0..1000 {
        let suffix = if n == 0 { String::new() } else { format!(" ({n})") };
        let path = dir.join(format!("{stem}{suffix}.{ext}"));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut f) => {
                f.write_all(content.as_bytes()).map_err(|e| e.to_string())?;
                return Ok(path.to_string_lossy().to_string());
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("Terlalu banyak file dengan nama yang sama".into())
}

#[tauri::command(async)]
fn search_pages(
    state: State<'_, AppState>,
    payload: SearchPayload,
) -> Result<Vec<SearchHit>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    storage::search_pages_fts(&db, &payload.query, payload.limit.unwrap_or(50))
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn create_verified_backup(state: State<'_, AppState>) -> Result<BackupResult, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let res = backup::create_verified_backup(&db, &state.backup_dir, 10).map_err(|e| e.to_string())?;
    copy_dir(&state.attachments_dir, &state.backup_dir.join("attachments"))
        .map_err(|e| format!("Backup lampiran gagal: {e}"))?;
    Ok(res)
}

#[tauri::command(async)]
fn auto_backup(state: State<'_, AppState>) -> Result<bool, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let newest = backup::list_backups(&state.backup_dir).into_iter().next();
    let age = newest
        .and_then(|n| std::fs::metadata(state.backup_dir.join(n)).and_then(|m| m.modified()).ok())
        .and_then(|t| t.elapsed().ok());
    if age.is_some_and(|a| a.as_secs() < 24 * 3600) {
        return Ok(false);
    }
    backup::create_verified_backup(&db, &state.backup_dir, 10).map_err(|e| e.to_string())?;
    copy_dir(&state.attachments_dir, &state.backup_dir.join("attachments"))
        .map_err(|e| format!("Backup lampiran gagal: {e}"))?;
    Ok(true)
}

#[tauri::command(async)]
fn list_backups(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    Ok(backup::list_backups(&state.backup_dir))
}

#[tauri::command(async)]
fn restore_backup(state: State<'_, AppState>, name: String) -> Result<(), String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    // Lampiran disalin dulu: kalau gagal, database belum disentuh
    copy_dir(&state.backup_dir.join("attachments"), &state.attachments_dir)
        .map_err(|e| format!("Pulihkan lampiran gagal: {e}"))?;
    backup::restore_backup(&mut db, &state.backup_dir, &name).map_err(|e| e.to_string())?;
    recovery::mark_session_active(&db).map_err(|e| e.to_string())?;
    drop(db);
    if let Ok(mut guard) = state.startup_recovery.lock() {
        *guard = None;
    }
    Ok(())
}

#[tauri::command(async)]
fn get_db_stats(state: State<'_, AppState>) -> Result<DbStats, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    storage::get_db_stats(&db).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn save_attachment(
    state: State<'_, AppState>,
    payload: SaveAttachmentInput,
) -> Result<AttachmentMeta, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    attachments::save_attachment(&db, &state.attachments_dir, payload).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn read_attachment_data_url(
    state: State<'_, AppState>,
    payload: AttachmentIdPayload,
) -> Result<AttachmentDataResult, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    attachments::read_attachment_data_url(&db, &state.attachments_dir, &payload.attachment_id)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn list_page_attachments(
    state: State<'_, AppState>,
    payload: PageIdPayload,
) -> Result<Vec<AttachmentMeta>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    attachments::list_page_attachments(&db, &payload.page_id).map_err(|e| e.to_string())
}

fn copy_dir(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    if !from.exists() {
        return Ok(());
    }
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let dst = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &dst)?;
        } else {
            std::fs::copy(e.path(), dst)?;
        }
    }
    Ok(())
}

fn main() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }))
        .setup(|app| {
            let data_dir = app
                .path()
                .app_local_data_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("linote-windows"));
            let _ = std::fs::create_dir_all(&data_dir);
            let db_path = data_dir.join("linote.db");
            let backup_dir = data_dir.join("backups");
            let attachments_dir = data_dir.join("attachments");

            let database = Database::open(&db_path)?;
            storage::seed_starter_data_if_empty(&database)?;

            let recovery_check = recovery::check_crash_recovery(&database)?;
            recovery::mark_session_active(&database)?;

            app.manage(AppState {
                db: Mutex::new(database),
                backup_dir,
                attachments_dir,
                startup_recovery: Mutex::new(Some(recovery_check)),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_workspace_tree,
            get_page,
            create_notebook,
            create_section,
            create_page,
            save_page,
            save_page_delta,
            reindex_page_fts,
            save_recovery_draft,
            get_startup_recovery,
            restore_recovery_draft,
            discard_recovery_draft,
            list_versions,
            restore_version,
            trash_page,
            restore_trashed_page,
            delete_page_permanently,
            manage_item,
            export_text,
            auto_backup,
            list_backups,
            restore_backup,
            search_pages,
            create_verified_backup,
            get_db_stats,
            save_attachment,
            read_attachment_data_url,
            list_page_attachments
        ])
        .build(tauri::generate_context!())
        .expect("gagal membangun linote-windows");

    app.run(|app_handle, event| {
        if let tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit = event {
            if let Some(state) = app_handle.try_state::<AppState>() {
                if let Ok(db) = state.db.lock() {
                    let _ = recovery::mark_clean_shutdown(&db);
                }
            }
        }
    });
}
