use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Notebook {
    pub id: String,
    pub name: String,
    pub color: String,
    pub sort_order: i64,
    pub is_default: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
    pub unknown_fields_json: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SectionGroup {
    pub id: String,
    pub notebook_id: String,
    pub name: String,
    pub sort_order: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Section {
    pub id: String,
    pub notebook_id: String,
    pub section_group_id: Option<String>,
    pub name: String,
    pub color: String,
    pub sort_order: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageMeta {
    pub id: String,
    pub section_id: String,
    pub parent_page_id: Option<String>,
    pub title: String,
    pub title_manual: bool,
    pub color: Option<String>,
    pub paper: String,
    pub tags: Vec<String>,
    pub pinned: bool,
    pub pinned_at: Option<i64>,
    pub favorite: bool,
    pub archived: bool,
    pub locked: bool,
    pub enc_json: Option<String>,
    pub trashed: bool,
    pub trashed_at: Option<i64>,
    pub sort_order: i64,
    pub revision: i64,
    pub content_hash: String,
    pub device_id: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
    pub unknown_fields_json: Option<String>,
    pub checklist_total: i64,
    pub checklist_done: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Block {
    pub id: String,
    pub page_id: String,
    pub block_type: String,
    pub content_json: String,
    pub plain_text: String,
    pub checked: bool,
    pub tags: Vec<String>,
    pub sort_order: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub unknown_fields_json: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageFull {
    pub meta: PageMeta,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionSnapshot {
    pub id: String,
    pub page_id: String,
    pub title: String,
    pub blocks_json: String,
    pub content_hash: String,
    pub reason: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecoveryDraft {
    pub page_id: String,
    pub title: String,
    pub blocks_json: String,
    pub updated_at: i64,
    pub app_session_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecoveryCheckResult {
    pub unclean_shutdown: bool,
    pub drafts: Vec<RecoveryDraft>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupResult {
    pub file_name: String,
    pub file_path: String,
    pub byte_size: u64,
    pub integrity_ok: bool,
    pub pruned_count: usize,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchHit {
    pub page_id: String,
    pub section_id: String,
    pub notebook_id: String,
    pub title: String,
    pub snippet: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DbStats {
    pub db_path: String,
    pub journal_mode: String,
    pub schema_version: i64,
    pub notebooks: i64,
    pub sections: i64,
    pub pages_active: i64,
    pub pages_trashed: i64,
    pub blocks: i64,
    pub versions: i64,
    pub db_bytes: u64,
}

// --- Command Input Payloads ---

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateNotebookInput {
    pub id: Option<String>,
    pub name: String,
    pub color: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateSectionInput {
    pub id: Option<String>,
    pub notebook_id: String,
    pub section_group_id: Option<String>,
    pub name: String,
    pub color: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreatePageInput {
    pub id: Option<String>,
    pub section_id: String,
    pub parent_page_id: Option<String>,
    pub title: String,
    pub locked: Option<bool>,
    pub enc_json: Option<String>,
    pub unknown_fields_json: Option<String>,
    pub blocks: Option<Vec<BlockInput>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlockInput {
    pub id: Option<String>,
    pub block_type: String,
    pub content_json: String,
    pub plain_text: String,
    pub checked: Option<bool>,
    pub tags: Option<Vec<String>>,
    pub unknown_fields_json: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavePageInput {
    pub page_id: String,
    pub title: String,
    pub title_manual: Option<bool>,
    pub tags: Option<Vec<String>>,
    pub pinned: Option<bool>,
    pub locked: Option<bool>,
    pub blocks: Vec<BlockInput>,
    pub create_version: Option<bool>,
    pub version_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlockDeltaUpdate {
    pub id: String,
    pub block_type: String,
    pub content_json: String,
    pub plain_text: String,
    pub checked: Option<bool>,
    pub tags: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavePageDeltaInput {
    pub page_id: String,
    pub title: String,
    pub title_manual: Option<bool>,
    pub pinned: Option<bool>,
    pub locked: Option<bool>,
    pub updated_blocks: Vec<BlockDeltaUpdate>,
    pub defer_fts: Option<bool>,
    #[serde(default)]
    pub create_version: Option<bool>,
    #[serde(default)]
    pub version_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceTree {
    pub notebooks: Vec<Notebook>,
    pub sections: Vec<Section>,
    pub pages: Vec<PageMeta>,
    pub trashed_pages: Vec<PageMeta>,
    pub stats: DbStats,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttachmentMeta {
    pub id: String,
    pub page_id: String,
    pub file_name: String,
    pub mime_type: String,
    pub byte_size: i64,
    pub sha256: String,
    pub rel_path: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveAttachmentInput {
    pub page_id: String,
    pub file_name: String,
    pub mime_type: String,
    pub data_base64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttachmentDataResult {
    pub id: String,
    pub file_name: String,
    pub mime_type: String,
    pub data_url: String,
}
