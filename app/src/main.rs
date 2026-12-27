#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use linote_windows::attachments;
use linote_windows::backup;
use linote_windows::db::Database;
use linote_windows::models::{
    AttachmentDataResult, AttachmentMeta, BackupResult, BlockInput, CreateNotebookInput,
    CreatePageInput, CreateSectionInput, DbStats, Notebook, PageFull, RecoveryCheckResult,
    SaveAttachmentInput, SavePageInput, SearchHit, Section, VersionSnapshot, WorkspaceTree,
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
struct SearchPayload {
    query: String,
    limit: Option<i64>,
}

#[tauri::command]
fn get_workspace_tree(state: State<'_, AppState>) -> Result<WorkspaceTree, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    storage::get_workspace_tree(&db).map_err(|e| e.to_string())
}

#[tauri::command]
fn get_page(state: State<'_, AppState>, payload: PageIdPayload) -> Result<PageFull, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    storage::get_page_full(&db, &payload.page_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn create_notebook(
    state: State<'_, AppState>,
    payload: CreateNotebookInput,
) -> Result<Notebook, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    storage::create_notebook(&db, payload).map_err(|e| e.to_string())
}

#[tauri::command]
fn create_section(
    state: State<'_, AppState>,
    payload: CreateSectionInput,
) -> Result<Section, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    storage::create_section(&db, payload).map_err(|e| e.to_string())
}

#[tauri::command]
fn create_page(state: State<'_, AppState>, payload: CreatePageInput) -> Result<PageFull, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    storage::create_page(&db, payload).map_err(|e| e.to_string())
}

#[tauri::command]
fn save_page(state: State<'_, AppState>, payload: SavePageInput) -> Result<PageFull, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    storage::save_page(&db, payload).map_err(|e| e.to_string())
}

#[tauri::command]
fn save_recovery_draft(
    state: State<'_, AppState>,
    payload: RecoveryDraftPayload,
) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    recovery::save_recovery_draft(&db, &payload.page_id, &payload.title, &payload.blocks)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_startup_recovery(state: State<'_, AppState>) -> Result<RecoveryCheckResult, String> {
    let guard = state.startup_recovery.lock().map_err(|e| e.to_string())?;
    if let Some(ref res) = *guard {
        return Ok(res.clone());
    }
    let db = state.db.lock().map_err(|e| e.to_string())?;
    recovery::check_crash_recovery(&db).map_err(|e| e.to_string())
}

#[tauri::command]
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

#[tauri::command]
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

#[tauri::command]
fn list_versions(
    state: State<'_, AppState>,
    payload: PageIdPayload,
) -> Result<Vec<VersionSnapshot>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    storage::list_versions(&db, &payload.page_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn restore_version(
    state: State<'_, AppState>,
    payload: RestoreVersionPayload,
) -> Result<PageFull, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    storage::restore_version(&db, &payload.page_id, &payload.version_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn trash_page(state: State<'_, AppState>, payload: PageIdPayload) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    storage::trash_page(&db, &payload.page_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn restore_trashed_page(state: State<'_, AppState>, payload: PageIdPayload) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    storage::restore_trashed_page(&db, &payload.page_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_page_permanently(
    state: State<'_, AppState>,
    payload: PageIdPayload,
) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    storage::delete_page_permanently(&db, &payload.page_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn search_pages(
    state: State<'_, AppState>,
    payload: SearchPayload,
) -> Result<Vec<SearchHit>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    storage::search_pages_fts(&db, &payload.query, payload.limit.unwrap_or(50))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn create_verified_backup(state: State<'_, AppState>) -> Result<BackupResult, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    backup::create_verified_backup(&db, &state.backup_dir, 10).map_err(|e| e.to_string())
}

#[tauri::command]
fn get_db_stats(state: State<'_, AppState>) -> Result<DbStats, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    storage::get_db_stats(&db).map_err(|e| e.to_string())
}

#[tauri::command]
fn save_attachment(
    state: State<'_, AppState>,
    payload: SaveAttachmentInput,
) -> Result<AttachmentMeta, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    attachments::save_attachment(&db, &state.attachments_dir, payload).map_err(|e| e.to_string())
}

#[tauri::command]
fn read_attachment_data_url(
    state: State<'_, AppState>,
    payload: AttachmentIdPayload,
) -> Result<AttachmentDataResult, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    attachments::read_attachment_data_url(&db, &state.attachments_dir, &payload.attachment_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_page_attachments(
    state: State<'_, AppState>,
    payload: PageIdPayload,
) -> Result<Vec<AttachmentMeta>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    attachments::list_page_attachments(&db, &payload.page_id).map_err(|e| e.to_string())
}

fn main() {
    let app = tauri::Builder::default()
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
            save_recovery_draft,
            get_startup_recovery,
            restore_recovery_draft,
            discard_recovery_draft,
            list_versions,
            restore_version,
            trash_page,
            restore_trashed_page,
            delete_page_permanently,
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
