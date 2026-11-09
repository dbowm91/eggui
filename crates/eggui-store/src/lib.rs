//! SQLite conversation, branch, generation run, and event journal storage.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use eggui_core::{
    ConversationSummary, GENERATION_EVENT_VERSION, GenerationEvent, GenerationEventKind,
    MessageRecord, ResearchBundle, ResearchPaperArtifact, RunRecord, RunStatus,
};
use rusqlite::functions::FunctionFlags;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::Deserialize;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::task;
use uuid::Uuid;

pub const SCHEMA_VERSION: i64 = 15;
const CHECKPOINT_BYTES: usize = 4096;
const MAX_EVENT_REPLAY: usize = 500;
const MAX_EVENT_BYTES: usize = 128 * 1024;
/// A `widget_ready` event carries the tool input, `structuredContent`, and
/// `_meta`, so it gets the M004 256 KiB cap instead of the general 128 KiB.
const MAX_WIDGET_EVENT_BYTES: usize = 256 * 1024;
const MAX_WIDGET_PART_BYTES: usize = 256 * 1024;
const MAX_WIDGETS_PER_MESSAGE: usize = 4;
const MAX_GENERATED_OUTPUT_BYTES: usize = 2 * 1024 * 1024;
const MAX_WORK_REASONING_CHARS: usize = 32_000;
const MAX_WORK_EVENTS: usize = 64;
const MAX_ACTIVE_RUNS: i64 = 8;
const MAX_MEMORY_TITLE_BYTES: usize = 200;
const MAX_MEMORY_CONTENT_BYTES: usize = 4096;
const MAX_MEMORY_KEYS_BYTES: usize = 1024;
const MAX_MEMORY_ENTITIES: usize = 16;
const MAX_MEMORY_ENTITY_BYTES: usize = 200;
const MAX_MEMORY_SOURCES_BYTES: usize = 16 * 1024;
const MAX_MEMORY_SOURCES_ITEMS: usize = 16;
const MAX_GAP_ITEMS: usize = 8;
const MAX_GAP_CHARS: usize = 300;
const MAX_INCOMPLETE_CHARS: usize = 300;
const MAX_RESEARCH_BUNDLE_ID_BYTES: usize = 128;
const MAX_RESEARCH_BUNDLE_QUESTION_BYTES: usize = 2_000;
const MAX_RESEARCH_BUNDLE_JSON_BYTES: usize = 48 * 1024;
const MAX_RESEARCH_BUNDLE_PART_BYTES: usize = 8_000;
const MAX_WIDGET_SNAPSHOT_BYTES: usize = 256 * 1024;
const MAX_WIDGET_SNAPSHOT_ROWS: usize = 2_000;
const MAX_WIDGET_SNAPSHOT_COLUMNS: usize = 64;
const MAX_WIDGET_SNAPSHOT_ROW_COUNT: i64 = 10_000_000;
const MAX_EXPORT_WIDGET_SNAPSHOT_BYTES: usize = 32 * 1024 * 1024;
const MAX_SUBAGENT_MODEL_CHARS: usize = 300;
const MAX_RESOLVER_DOMAIN_HOSTS: usize = 32;
const MAX_RESOLVER_DOMAIN_HOST_CHARS: usize = 253;
pub const MEMORY_RETRIEVAL_VERSION: u32 = 1;

/// Normalizes the comma-separated extra-resolver-domain setting: lowercase,
/// trimmed, deduplicated, bounded host count and host length. Validation of
/// hostname shape happens in the server; the store only bounds the value.
fn bounded_resolver_domains(value: &str) -> String {
    let mut hosts: Vec<String> = Vec::new();
    for raw in value.split(',') {
        let host = raw.trim().trim_end_matches('.').to_ascii_lowercase();
        if host.is_empty() || host.len() > MAX_RESOLVER_DOMAIN_HOST_CHARS {
            continue;
        }
        if !hosts.contains(&host) {
            hosts.push(host);
        }
        if hosts.len() >= MAX_RESOLVER_DOMAIN_HOSTS {
            break;
        }
    }
    hosts.join(",")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreError(pub String);

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for StoreError {}
impl From<rusqlite::Error> for StoreError {
    fn from(_: rusqlite::Error) -> Self {
        Self("SQLite operation failed.".into())
    }
}

#[derive(Debug, Clone)]
pub struct BeginRun {
    pub conversation_id: String,
    pub user_content: String,
    pub tool: Option<String>,
    pub attachments: Vec<serde_json::Value>,
    pub evidence_ids: Vec<String>,
    pub model_connection_id: String,
    pub model_id: String,
}

#[derive(Debug, Clone)]
pub struct StartedRun {
    pub user_message: MessageRecord,
    pub run: RunRecord,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConversationDetail {
    pub conversation: ConversationSummary,
    pub messages: Vec<MessageRecord>,
    pub branches: Vec<BranchRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BranchRecord {
    pub id: String,
    pub conversation_id: String,
    pub name: String,
    pub tip_message_id: Option<String>,
    pub created_at_ms: i64,
    pub parent_branch_id: Option<String>,
    pub fork_message_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchResult {
    pub message_id: String,
    pub conversation_id: String,
    pub conversation_title: String,
    pub branch_id: String,
    pub branch_name: String,
    pub role: String,
    pub snippet: String,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderRecord {
    pub id: String,
    pub name: String,
    pub created_at_ms: i64,
    #[serde(default = "default_project_only")]
    pub memory_mode: String,
    /// Presentation-only identity metadata. Unknown keys fall back in the
    /// client; the store validates key shape but not membership.
    #[serde(default)]
    pub pinned: bool,
    #[serde(default = "default_project_icon")]
    pub icon: String,
    #[serde(default = "default_project_color")]
    pub color: String,
    /// Owner-authored project instructions. Never memory; immutable per run.
    #[serde(default)]
    pub instructions: Option<String>,
}

fn default_project_only() -> String {
    "project_only".into()
}

fn default_project_icon() -> String {
    "folder".into()
}

fn default_project_color() -> String {
    "slate".into()
}

/// Fixed, user-safe project error messages. The HTTP layer maps these exact
/// strings to specific error codes, so they must never contain SQL text.
pub const PROJECT_NAME_INVALID: &str = "Project name must contain 1 to 80 bytes.";
pub const PROJECT_NAME_DUPLICATE: &str = "A project with that name already exists.";
pub const PROJECT_ICON_INVALID: &str =
    "Project icon must be a lowercase key of at most 32 characters.";
pub const PROJECT_COLOR_INVALID: &str =
    "Project color must be a lowercase key of at most 32 characters.";
pub const PROJECT_INSTRUCTIONS_INVALID: &str =
    "Project instructions must be at most 8000 bytes after trimming.";
pub const PROJECT_MEMORY_MODE_INVALID: &str = "Unsupported project memory mode.";
pub const PROJECT_NOT_FOUND: &str = "That project was not found.";
pub const PROJECT_DELETED: &str = "project removed";

pub const MAX_PROJECT_NAME_BYTES: usize = 80;
pub const MAX_PROJECT_INSTRUCTIONS_BYTES: usize = 8000;
pub const MAX_PROJECT_KEY_BYTES: usize = 32;
pub const DEFAULT_PROJECT_ICON: &str = "folder";
pub const DEFAULT_PROJECT_COLOR: &str = "slate";

pub const MEMORY_SCOPES: [&str; 2] = ["global", "project"];
pub const MEMORY_KINDS: [&str; 8] = [
    "profile",
    "preference",
    "fact",
    "relationship",
    "goal",
    "decision",
    "constraint",
    "other",
];
pub const MEMORY_SENSITIVITIES: [&str; 2] = ["normal", "sensitive"];
pub const MEMORY_STATUSES: [&str; 2] = ["active", "superseded"];
pub const MEMORY_ORIGINS: [&str; 4] = ["manual", "explicit", "import", "inferred"];
pub const FOLDER_MEMORY_MODES: [&str; 3] = ["project_only", "inherit_global", "off"];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MemoryItem {
    pub id: String,
    pub scope: String,
    pub folder_id: Option<String>,
    pub kind: String,
    pub title: String,
    pub content: String,
    pub retrieval_keys: String,
    pub confidence: f64,
    pub importance: i64,
    pub sensitivity: String,
    pub pinned: bool,
    pub origin: String,
    pub status: String,
    pub valid_from_ms: i64,
    pub valid_to_ms: Option<i64>,
    pub superseded_by: Option<String>,
    pub source_conversation_id: Option<String>,
    pub source_message_id: Option<String>,
    pub source_run_id: Option<String>,
    pub source_label: Option<String>,
    pub source_excerpt: Option<String>,
    pub entities: Vec<String>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub last_used_at_ms: Option<i64>,
    pub use_count: i64,
    #[serde(default)]
    pub user_edited: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub content_hash: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewMemory {
    pub scope: String,
    #[serde(default)]
    pub folder_id: Option<String>,
    pub kind: String,
    pub title: String,
    pub content: String,
    #[serde(default)]
    pub retrieval_keys: Option<String>,
    #[serde(default)]
    pub confidence: Option<f64>,
    #[serde(default)]
    pub importance: Option<i64>,
    #[serde(default)]
    pub sensitivity: Option<String>,
    #[serde(default)]
    pub pinned: Option<bool>,
    #[serde(default)]
    pub origin: Option<String>,
    #[serde(default)]
    pub entities: Vec<String>,
    #[serde(default)]
    pub source_conversation_id: Option<String>,
    #[serde(default)]
    pub source_message_id: Option<String>,
    #[serde(default)]
    pub source_run_id: Option<String>,
    #[serde(default)]
    pub source_label: Option<String>,
    #[serde(default)]
    pub source_excerpt: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct MemoryPatch {
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub retrieval_keys: Option<String>,
    #[serde(default)]
    pub confidence: Option<f64>,
    #[serde(default)]
    pub importance: Option<i64>,
    #[serde(default)]
    pub sensitivity: Option<String>,
    #[serde(default)]
    pub pinned: Option<bool>,
    #[serde(default)]
    pub entities: Option<Vec<String>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct MemoryQuery {
    #[serde(default)]
    pub q: Option<String>,
    #[serde(default)]
    pub scope: Option<String>,
    #[serde(default)]
    pub folder_id: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub pinned: Option<bool>,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub offset: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MemoryScore {
    pub item: MemoryItem,
    pub score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemorySource {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub scope: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MemorySnapshot {
    pub status: String,
    #[serde(default)]
    pub policy: Option<String>,
    #[serde(default)]
    pub scope: Option<String>,
    #[serde(default)]
    pub inherited_global: bool,
    #[serde(default)]
    pub retrieval_version: u32,
    #[serde(default)]
    pub item_ids: Vec<String>,
    #[serde(default)]
    pub items: Vec<MemorySource>,
    #[serde(default)]
    pub scores: Vec<f64>,
    #[serde(default)]
    pub rendered_bytes: usize,
    #[serde(default)]
    pub rendered: String,
    #[serde(default)]
    pub conversation_summary_version: Option<i64>,
    #[serde(default)]
    pub project_summary_version: Option<i64>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ConversationDraft {
    pub conversation_id: String,
    pub content: String,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WebEvidence {
    pub id: String,
    pub conversation_id: String,
    pub title: String,
    pub url: String,
    pub snippet: String,
    pub trust: String,
    pub content_snapshot: Option<String>,
    pub snapshot_sha256: Option<String>,
    pub created_at_ms: i64,
    pub fetched_at_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortableConversation {
    pub conversation: ConversationSummary,
    pub title_is_manual: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderAssignment {
    pub conversation_id: String,
    pub folder_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConversationSummaryRecord {
    pub conversation_id: String,
    pub branch_id: String,
    pub through_message_id: Option<String>,
    pub summary: String,
    pub version: i64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProjectSummaryRecord {
    pub folder_id: String,
    pub summary: String,
    pub source_version: i64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemoryJob {
    pub id: String,
    pub conversation_id: String,
    pub branch_id: String,
    pub through_message_id: String,
    pub run_id: Option<String>,
    pub model_connection_id: String,
    pub model_id: String,
    pub state: String,
    pub attempts: i64,
    pub idempotency_key: String,
    pub next_attempt_at_ms: i64,
    pub first_queued_at_ms: i64,
    pub last_error: Option<String>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewMemoryJob {
    pub conversation_id: String,
    pub branch_id: String,
    pub through_message_id: String,
    #[serde(default)]
    pub run_id: Option<String>,
    pub model_connection_id: String,
    pub model_id: String,
}

#[derive(Debug, Clone)]
pub struct MemoryCandidate {
    pub memory: NewMemory,
    pub supersede_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WidgetSnapshot {
    pub message_id: String,
    pub widget_id: String,
    pub spec_sha256: String,
    pub columns: serde_json::Value,
    pub rows: serde_json::Value,
    pub row_count: i64,
    pub truncated: bool,
    pub computed_at_ms: i64,
}

#[derive(Debug, Clone)]
pub struct NewWidgetSnapshot {
    pub message_id: String,
    pub widget_id: String,
    pub spec_sha256: String,
    pub columns: serde_json::Value,
    pub rows: serde_json::Value,
    pub row_count: i64,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportData {
    pub format_version: u32,
    pub conversations: Vec<PortableConversation>,
    pub branches: Vec<BranchRecord>,
    pub messages: Vec<MessageRecord>,
    pub runs: Vec<RunRecord>,
    pub events: Vec<GenerationEvent>,
    pub folders: Vec<FolderRecord>,
    pub folder_assignments: Vec<FolderAssignment>,
    #[serde(default)]
    pub memories: Vec<MemoryItem>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub widget_snapshots: Vec<WidgetSnapshot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportBundle {
    pub format_version: u32,
    pub sha256: String,
    pub data: ExportData,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportMode {
    Merge,
    Replace,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportPreview {
    pub conversations: usize,
    pub branches: usize,
    pub messages: usize,
    pub runs: usize,
    pub memories: usize,
    pub widget_snapshots: usize,
    pub dropped_widget_snapshots: usize,
    /// Malformed or unsupported Tier 3 widget parts/events dropped on import.
    pub dropped_widgets: usize,
    pub existing_id_conflicts: usize,
}

#[derive(Debug, Clone)]
pub struct AppendResult {
    pub inserted: bool,
    pub run: RunRecord,
}

#[derive(Debug, Clone)]
pub struct Store {
    path: PathBuf,
}

impl Store {
    pub async fn open(path: impl Into<PathBuf>) -> Result<Self, StoreError> {
        let path = path.into();
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            ensure_private_dir(parent)
                .map_err(|_| StoreError("Cannot prepare private data directory.".into()))?;
        }
        let migration_path = path.clone();
        task::spawn_blocking(move || initialize(&migration_path))
            .await
            .map_err(|_| StoreError("Store initialization task failed.".into()))??;
        set_private_file(&path)
            .map_err(|_| StoreError("Cannot secure conversation database.".into()))?;
        let store = Self { path };
        store.recover_incomplete_runs().await?;
        Ok(store)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub async fn integrity_check(&self) -> Result<bool, StoreError> {
        self.call(|connection| {
            let result: String =
                connection.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
            Ok(result == "ok")
        })
        .await
    }

    pub async fn web_search_enabled(&self) -> Result<bool, StoreError> {
        self.call(|connection| {
            let value: Option<String> = connection
                .query_row(
                    "SELECT value FROM app_settings WHERE key='web_search_enabled'",
                    [],
                    |row| row.get(0),
                )
                .optional()?;
            Ok(value.as_deref() != Some("0"))
        })
        .await
    }

    pub async fn set_web_search_enabled(&self, enabled: bool) -> Result<(), StoreError> {
        self.call(move |connection| {
            connection.execute(
                "INSERT INTO app_settings(key,value) VALUES('web_search_enabled',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                [if enabled { "1" } else { "0" }],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn web_search_max_tier(&self) -> Result<String, StoreError> {
        let value = self
            .setting_string("web_search_max_tier", "thorough")
            .await?;
        Ok(match value.as_str() {
            "standard" | "thorough" => value,
            _ => "thorough".into(),
        })
    }

    pub async fn set_web_search_max_tier(&self, value: &str) -> Result<(), StoreError> {
        self.set_setting_string("web_search_max_tier", value.to_owned())
            .await
    }

    pub async fn web_search_standard_deadline_seconds(&self) -> Result<u64, StoreError> {
        self.setting_u64("web_search_standard_deadline_seconds", 180)
            .await
    }

    pub async fn set_web_search_standard_deadline_seconds(
        &self,
        value: u64,
    ) -> Result<(), StoreError> {
        self.set_setting_u64("web_search_standard_deadline_seconds", value)
            .await
    }

    pub async fn web_search_thorough_deadline_seconds(&self) -> Result<u64, StoreError> {
        self.setting_u64("web_search_thorough_deadline_seconds", 600)
            .await
    }

    pub async fn set_web_search_thorough_deadline_seconds(
        &self,
        value: u64,
    ) -> Result<(), StoreError> {
        self.set_setting_u64("web_search_thorough_deadline_seconds", value)
            .await
    }

    /// Comma-separated owner extensions for the resolver host allowlist.
    /// Defaults to empty (the curated allowlist only).
    pub async fn web_search_resolver_domains(&self) -> Result<String, StoreError> {
        let value = self
            .setting_string("web_search_resolver_domains", "")
            .await?;
        Ok(bounded_resolver_domains(&value))
    }

    pub async fn set_web_search_resolver_domains(&self, value: &str) -> Result<(), StoreError> {
        self.set_setting_string(
            "web_search_resolver_domains",
            bounded_resolver_domains(value),
        )
        .await
    }

    pub async fn web_search_subagent_enabled(&self) -> Result<bool, StoreError> {
        self.setting_flag("web_search_subagent_enabled", true).await
    }

    pub async fn set_web_search_subagent_enabled(&self, enabled: bool) -> Result<(), StoreError> {
        self.set_setting_flag("web_search_subagent_enabled", enabled)
            .await
    }

    pub async fn web_search_subagent_model(&self) -> Result<String, StoreError> {
        let value = self.setting_string("web_search_subagent_model", "").await?;
        Ok(value.chars().take(MAX_SUBAGENT_MODEL_CHARS).collect())
    }

    pub async fn set_web_search_subagent_model(&self, value: &str) -> Result<(), StoreError> {
        let value = value
            .trim()
            .chars()
            .take(MAX_SUBAGENT_MODEL_CHARS)
            .collect::<String>();
        self.set_setting_string("web_search_subagent_model", value)
            .await
    }

    pub async fn web_search_subagent_max_global(&self) -> Result<u64, StoreError> {
        self.setting_u64("web_search_subagent_max_global", 10).await
    }

    pub async fn set_web_search_subagent_max_global(&self, value: u64) -> Result<(), StoreError> {
        self.set_setting_u64("web_search_subagent_max_global", value)
            .await
    }

    pub async fn web_search_subagent_max_per_run(&self) -> Result<u64, StoreError> {
        self.setting_u64("web_search_subagent_max_per_run", 3).await
    }

    pub async fn set_web_search_subagent_max_per_run(&self, value: u64) -> Result<(), StoreError> {
        self.set_setting_u64("web_search_subagent_max_per_run", value)
            .await
    }

    pub async fn create_conversation(&self) -> Result<ConversationSummary, StoreError> {
        self.create_conversation_in_folder(None).await
    }

    /// Create an unfiled or project-filed chat atomically. A missing project
    /// leaves no conversation, branch, or assignment behind.
    pub async fn create_conversation_in_folder(
        &self,
        folder_id: Option<String>,
    ) -> Result<ConversationSummary, StoreError> {
        if folder_id
            .as_ref()
            .is_some_and(|id| id.is_empty() || id.len() > 128)
        {
            return Err(StoreError(PROJECT_NOT_FOUND.into()));
        }
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let now = now_ms();
            let conversation_id = Uuid::new_v4().to_string();
            let branch_id = Uuid::new_v4().to_string();
            let folder_name = if let Some(folder_id) = folder_id.as_deref() {
                let name: Option<String> = transaction
                    .query_row("SELECT name FROM folders WHERE id=?1", [folder_id], |row| row.get(0))
                    .optional()?;
                let Some(name) = name else {
                    return Err(StoreError(PROJECT_NOT_FOUND.into()));
                };
                Some(name)
            } else {
                None
            };
            transaction.execute("INSERT INTO conversations(id,title,created_at_ms,updated_at_ms,selected_branch_id,archived,pinned,instructions,model_web_search) VALUES(?1,'New conversation',?2,?2,?3,0,0,NULL,1)", params![conversation_id, now, branch_id])?;
            transaction.execute("INSERT INTO branches(id,conversation_id,name,tip_message_id,created_at_ms) VALUES(?1,?2,'Main',NULL,?3)", params![branch_id, conversation_id, now])?;
            if let Some(folder_id) = folder_id.as_deref() {
                transaction.execute("INSERT INTO conversation_folders(conversation_id,folder_id) VALUES(?1,?2)", params![conversation_id, folder_id])?;
            }
            transaction.commit()?;
            Ok(ConversationSummary { id: conversation_id, title: "New conversation".into(), created_at_ms: now, updated_at_ms: now, selected_branch_id: branch_id, archived: false, pinned: false, folder_id, folder_name, instructions:None, model_web_search:true, memory_enabled:true, model_ui:true, model_plugins:false })
        }).await
    }

    pub async fn list_conversations(
        &self,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<ConversationSummary>, StoreError> {
        self.list_conversations_filtered(limit, offset, false).await
    }

    pub async fn list_conversations_filtered(
        &self,
        limit: usize,
        offset: usize,
        include_archived: bool,
    ) -> Result<Vec<ConversationSummary>, StoreError> {
        let limit = limit.clamp(1, 100) as i64;
        let offset = offset.min(1_000_000) as i64;
        self.call(move |connection| {
            let mut statement = connection.prepare("SELECT id,title,created_at_ms,updated_at_ms,selected_branch_id,archived,pinned,(SELECT folder_id FROM conversation_folders WHERE conversation_id=conversations.id),(SELECT f.name FROM conversation_folders cf JOIN folders f ON f.id=cf.folder_id WHERE cf.conversation_id=conversations.id),instructions,model_web_search,memory_enabled,model_ui,model_plugins FROM conversations WHERE (?1 OR archived=0) ORDER BY pinned DESC,updated_at_ms DESC LIMIT ?2 OFFSET ?3")?;
            let rows = statement.query_map(params![include_archived,limit,offset], row_conversation)?;
            rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
        }).await
    }

    /// Project home: one project's chats by recency, with paging for long histories.
    /// Archived chats are excluded; pinned chats keep their recency position.
    pub async fn list_conversations_in_folder(
        &self,
        folder_id: String,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<ConversationSummary>, StoreError> {
        let limit = limit.clamp(1, 100) as i64;
        let offset = offset.min(1_000_000) as i64;
        self.call(move |connection| {
            let mut statement = connection.prepare("SELECT id,title,created_at_ms,updated_at_ms,selected_branch_id,archived,pinned,(SELECT folder_id FROM conversation_folders WHERE conversation_id=conversations.id),(SELECT f.name FROM conversation_folders cf JOIN folders f ON f.id=cf.folder_id WHERE cf.conversation_id=conversations.id),instructions,model_web_search,memory_enabled,model_ui,model_plugins FROM conversations WHERE archived=0 AND EXISTS(SELECT 1 FROM conversation_folders cf WHERE cf.conversation_id=conversations.id AND cf.folder_id=?1) ORDER BY updated_at_ms DESC,id LIMIT ?2 OFFSET ?3")?;
            let rows = statement.query_map(params![folder_id,limit,offset], row_conversation)?;
            rows.collect::<Result<Vec<_>,_>>().map_err(Into::into)
        }).await
    }

    pub async fn search_messages(
        &self,
        query: String,
        limit: usize,
        offset: usize,
        include_archived: bool,
    ) -> Result<Vec<SearchResult>, StoreError> {
        if query.len() > 512 {
            return Err(StoreError("Search query must be at most 512 bytes.".into()));
        }
        let Some(query) = escape_fts_query(&query) else {
            return Ok(Vec::new());
        };
        let limit = limit.clamp(1, 50) as i64;
        let offset = offset.min(1_000_000) as i64;
        self.call(move |connection| {
            let mut statement = connection.prepare("SELECT f.message_id,f.conversation_id,c.title,f.branch_id,b.name,f.role,snippet(message_fts,5,'[',']','…',14),m.created_at_ms FROM message_fts f JOIN conversations c ON c.id=f.conversation_id JOIN branches b ON b.id=f.branch_id JOIN messages m ON m.id=f.message_id WHERE message_fts MATCH ?1 AND (?2 OR c.archived=0) ORDER BY bm25(message_fts),m.created_at_ms DESC LIMIT ?3 OFFSET ?4")?;
            let rows = statement.query_map(params![query,include_archived,limit,offset], |row| Ok(SearchResult { message_id:row.get(0)?,conversation_id:row.get(1)?,conversation_title:row.get(2)?,branch_id:row.get(3)?,branch_name:row.get(4)?,role:row.get(5)?,snippet:row.get(6)?,created_at_ms:row.get(7)? }))?;
            rows.collect::<Result<Vec<_>,_>>().map_err(Into::into)
        }).await
    }

    pub async fn rebuild_search_index(&self) -> Result<(), StoreError> {
        self.call(|connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            transaction.execute("DELETE FROM message_fts", [])?;
            transaction.execute("INSERT INTO message_fts(message_id,conversation_id,branch_id,role,title,content) SELECT m.id,m.conversation_id,m.branch_id,m.role,CASE WHEN m.id=(SELECT first_message.id FROM messages first_message WHERE first_message.conversation_id=m.conversation_id ORDER BY first_message.created_at_ms,first_message.id LIMIT 1) THEN c.title ELSE '' END,coalesce((SELECT group_concat(strip_widget_fences(json_extract(j.value,'$.text')),' ') FROM json_each(m.content_json) j),'') FROM messages m JOIN conversations c ON c.id=m.conversation_id", [])?;
            transaction.commit()?;
            Ok(())
        }).await
    }

    pub async fn memory_enabled(&self) -> Result<bool, StoreError> {
        self.call(|connection| {
            let value: Option<String> = connection
                .query_row(
                    "SELECT value FROM app_settings WHERE key='memory_enabled'",
                    [],
                    |row| row.get(0),
                )
                .optional()?;
            Ok(value.as_deref() != Some("0"))
        })
        .await
    }

    pub async fn set_memory_enabled(&self, enabled: bool) -> Result<(), StoreError> {
        self.call(move |connection| {
            connection.execute(
                "INSERT INTO app_settings(key,value) VALUES('memory_enabled',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                [if enabled { "1" } else { "0" }],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn list_memories(&self, query: MemoryQuery) -> Result<Vec<MemoryItem>, StoreError> {
        if query.q.as_ref().is_some_and(|value| value.len() > 512) {
            return Err(StoreError("Memory query must be at most 512 bytes.".into()));
        }
        if query
            .status
            .as_ref()
            .is_some_and(|value| !MEMORY_STATUSES.contains(&value.as_str()))
        {
            return Err(StoreError("Unsupported memory status.".into()));
        }
        if query.pinned.is_some() && query.scope.is_none() && query.folder_id.is_some() {
            return Err(StoreError(
                "A project filter requires the project scope.".into(),
            ));
        }
        let limit = query.limit.unwrap_or(50).clamp(1, 100) as i64;
        let offset = query.offset.unwrap_or(0).min(1_000_000) as i64;
        let fts = query.q.as_deref().and_then(memory_fts_query);
        let scope = query.scope;
        let folder_id = query.folder_id;
        let status = query.status;
        let pinned = query.pinned.map(i64::from);
        self.call(move |connection| {
            let ids = if let Some(fts) = fts {
                let mut statement = connection.prepare("SELECT m.id FROM memory_fts f JOIN memories m ON m.id=f.memory_id WHERE memory_fts MATCH ?1 AND (?2 IS NULL OR m.scope=?2) AND (?3 IS NULL OR m.folder_id=?3) AND (?4 IS NULL OR m.status=?4) AND (?5 IS NULL OR m.pinned=?5) ORDER BY m.pinned DESC, m.importance DESC, bm25(memory_fts), m.updated_at_ms DESC LIMIT ?6 OFFSET ?7")?;
                statement
                    .query_map(
                        params![fts, scope, folder_id, status, pinned, limit, offset],
                        |row| row.get::<_, String>(0),
                    )?
                    .collect::<Result<Vec<_>, _>>()?
            } else {
                let mut statement = connection.prepare("SELECT m.id FROM memories m WHERE (?1 IS NULL OR m.scope=?1) AND (?2 IS NULL OR m.folder_id=?2) AND (?3 IS NULL OR m.status=?3) AND (?4 IS NULL OR m.pinned=?4) ORDER BY m.pinned DESC, m.importance DESC, m.updated_at_ms DESC, m.id LIMIT ?5 OFFSET ?6")?;
                statement
                    .query_map(params![scope, folder_id, status, pinned, limit, offset], |row| {
                        row.get::<_, String>(0)
                    })?
                    .collect::<Result<Vec<_>, _>>()?
            };
            ids.iter()
                .map(|id| {
                    load_memory(connection, id)?
                        .ok_or_else(|| StoreError("Stored memory disappeared.".into()))
                })
                .collect()
        })
        .await
    }

    pub async fn create_memory(&self, input: NewMemory) -> Result<MemoryItem, StoreError> {
        validate_new_memory(&input)?;
        let scope = input.scope;
        let folder_id = input.folder_id.filter(|value| !value.trim().is_empty());
        let kind = input.kind;
        let title = input.title.trim().to_owned();
        let content = input.content.trim().to_owned();
        let retrieval_keys = input.retrieval_keys.unwrap_or_default().trim().to_owned();
        let confidence = input.confidence.unwrap_or(0.9).clamp(0.0, 1.0);
        let importance = input.importance.unwrap_or(3).clamp(1, 5);
        let sensitivity = input.sensitivity.unwrap_or_else(|| "normal".into());
        let pinned = input.pinned.unwrap_or(kind == "profile");
        let origin = input.origin.unwrap_or_else(|| "manual".into());
        let entities = normalize_memory_entities(&input.entities)?;
        let source_conversation_id = bounded_optional(input.source_conversation_id, 128)?;
        let source_message_id = bounded_optional(input.source_message_id, 128)?;
        let source_run_id = bounded_optional(input.source_run_id, 128)?;
        let source_label =
            bounded_optional(input.source_label.map(|value| value.trim().to_owned()), 300)?;
        let source_excerpt = bounded_optional(
            input.source_excerpt.map(|value| value.trim().to_owned()),
            512,
        )?;
        let content_hash = memory_content_hash(&title, &content);
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            if scope == "project" {
                let exists: bool = transaction.query_row(
                    "SELECT EXISTS(SELECT 1 FROM folders WHERE id=?1)",
                    params![folder_id],
                    |row| row.get(0),
                )?;
                if !exists {
                    return Err(StoreError("The memory project was not found.".into()));
                }
            }
            let id = Uuid::new_v4().to_string();
            let now = now_ms();
            transaction.execute("INSERT INTO memories(id,scope,folder_id,kind,title,content,retrieval_keys,confidence,importance,sensitivity,pinned,origin,status,valid_from_ms,valid_to_ms,superseded_by,source_conversation_id,source_message_id,source_run_id,source_label,source_excerpt,created_at_ms,updated_at_ms,last_used_at_ms,use_count,user_edited,content_hash) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,'active',?13,NULL,NULL,?14,?15,?16,?17,?18,?13,?13,NULL,0,0,?19)", params![id, scope, folder_id, kind, title, content, retrieval_keys, confidence, importance, sensitivity, i64::from(pinned), origin, now, source_conversation_id, source_message_id, source_run_id, source_label, source_excerpt, content_hash])?;
            insert_memory_entities(&transaction, &id, &entities)?;
            let item = load_memory_tx(&transaction, &id)?
                .ok_or_else(|| StoreError("Stored memory disappeared.".into()))?;
            transaction.commit()?;
            Ok(item)
        })
        .await
    }

    pub async fn update_memory(
        &self,
        id: String,
        patch: MemoryPatch,
    ) -> Result<Option<MemoryItem>, StoreError> {
        for (value, allowed) in [
            (patch.kind.as_deref(), &MEMORY_KINDS as &[&str]),
            (
                patch.sensitivity.as_deref(),
                &MEMORY_SENSITIVITIES as &[&str],
            ),
        ] {
            if value.is_some_and(|value| !allowed.contains(&value)) {
                return Err(StoreError("Unsupported memory value.".into()));
            }
        }
        if patch
            .confidence
            .is_some_and(|confidence| !(0.0..=1.0).contains(&confidence))
        {
            return Err(StoreError(
                "Memory confidence must be between 0 and 1.".into(),
            ));
        }
        if patch
            .importance
            .is_some_and(|importance| !(1..=5).contains(&importance))
        {
            return Err(StoreError(
                "Memory importance must be between 1 and 5.".into(),
            ));
        }
        if let Some(entities) = patch.entities.as_deref() {
            let _ = normalize_memory_entities(entities)?;
        }
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let Some(existing) = load_memory_tx(&transaction, &id)? else {
                transaction.commit()?;
                return Ok(None);
            };
            let kind = patch.kind.unwrap_or(existing.kind);
            let title = patch
                .title
                .map(|value| value.trim().to_owned())
                .unwrap_or(existing.title);
            let content = patch
                .content
                .map(|value| value.trim().to_owned())
                .unwrap_or(existing.content);
            let retrieval_keys = patch
                .retrieval_keys
                .map(|value| value.trim().to_owned())
                .unwrap_or(existing.retrieval_keys);
            let confidence = patch.confidence.unwrap_or(existing.confidence);
            let importance = patch.importance.unwrap_or(existing.importance);
            let sensitivity = patch.sensitivity.unwrap_or(existing.sensitivity);
            let pinned = patch.pinned.unwrap_or(existing.pinned);
            validate_memory_fields(
                &kind,
                &title,
                &content,
                &retrieval_keys,
                confidence,
                importance,
                &sensitivity,
            )?;
            if credential_like(&title)
                || credential_like(&content)
                || credential_like(&retrieval_keys)
            {
                return Err(StoreError(
                    "Credential-like content cannot be stored as memory.".into(),
                ));
            }
            let content_hash = memory_content_hash(&title, &content);
            transaction.execute("UPDATE memories SET kind=?2,title=?3,content=?4,retrieval_keys=?5,confidence=?6,importance=?7,sensitivity=?8,pinned=?9,updated_at_ms=?10,user_edited=1,content_hash=?11 WHERE id=?1", params![id, kind, title, content, retrieval_keys, confidence, importance, sensitivity, i64::from(pinned), now_ms(), content_hash])?;
            if let Some(entities) = patch.entities {
                let entities = normalize_memory_entities(&entities)?;
                transaction.execute("DELETE FROM memory_entities WHERE memory_id=?1", [&id])?;
                insert_memory_entities(&transaction, &id, &entities)?;
            }
            let item = load_memory_tx(&transaction, &id)?
                .ok_or_else(|| StoreError("Stored memory disappeared.".into()))?;
            transaction.commit()?;
            Ok(Some(item))
        })
        .await
    }

    pub async fn delete_memory(&self, id: String) -> Result<bool, StoreError> {
        self.call(move |connection| {
            Ok(connection.execute("DELETE FROM memories WHERE id=?1", [&id])? == 1)
        })
        .await
    }

    pub async fn clear_memories(
        &self,
        scope: String,
        folder_id: Option<String>,
    ) -> Result<usize, StoreError> {
        match scope.as_str() {
            "global" if folder_id.is_some() => {
                return Err(StoreError(
                    "Global memory clear cannot name a project.".into(),
                ));
            }
            "project" if folder_id.as_deref().is_none_or(str::is_empty) => {
                return Err(StoreError(
                    "Project memory clear requires a project.".into(),
                ));
            }
            "global" | "project" => {}
            _ => return Err(StoreError("Unsupported memory scope.".into())),
        }
        self.call(move |connection| {
            let changed = if scope == "global" {
                connection.execute("DELETE FROM memories WHERE scope='global'", [])?
            } else {
                connection.execute(
                    "DELETE FROM memories WHERE scope='project' AND folder_id=?1",
                    params![folder_id],
                )?
            };
            Ok(changed)
        })
        .await
    }

    pub async fn retrieve_memories(
        &self,
        folder_id: Option<String>,
        query: String,
        limit: usize,
    ) -> Result<Vec<MemoryScore>, StoreError> {
        self.retrieve_memories_with_policy(folder_id, false, query, limit)
            .await
    }

    /// Retrieve memory under an explicit project policy. Global chats always
    /// read only global memory. Project chats read their project; `inherit_global`
    /// additionally reads global items at a small priority disadvantage.
    pub async fn retrieve_memories_with_policy(
        &self,
        folder_id: Option<String>,
        inherit_global: bool,
        query: String,
        limit: usize,
    ) -> Result<Vec<MemoryScore>, StoreError> {
        let limit = limit.clamp(1, 32);
        let terms = memory_terms(&query);
        let fts = memory_fts_query(&query);
        let temporal = is_temporal_query(&query);
        let folder_id = folder_id.filter(|value| !value.trim().is_empty());
        self.call(move |connection| {
            let now = now_ms();
            let mut scored = Vec::new();
            if let Some(folder_id) = folder_id.as_deref() {
                scored.extend(collect_memory_scores(
                    connection,
                    Some(folder_id),
                    fts.as_deref(),
                    &terms,
                    now,
                    5.0,
                    temporal,
                )?);
                if inherit_global {
                    scored.extend(collect_memory_scores(
                        connection,
                        None,
                        fts.as_deref(),
                        &terms,
                        now,
                        0.0,
                        temporal,
                    )?);
                }
            } else {
                scored.extend(collect_memory_scores(
                    connection,
                    None,
                    fts.as_deref(),
                    &terms,
                    now,
                    0.0,
                    temporal,
                )?);
            }
            scored.sort_by(|a, b| {
                b.score
                    .partial_cmp(&a.score)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| b.item.pinned.cmp(&a.item.pinned))
                    .then_with(|| b.item.updated_at_ms.cmp(&a.item.updated_at_ms))
                    .then_with(|| a.item.id.cmp(&b.item.id))
            });
            scored.truncate(limit);
            Ok(scored)
        })
        .await
    }

    pub async fn set_run_memory_snapshot(
        &self,
        run_id: String,
        snapshot: Option<MemorySnapshot>,
    ) -> Result<bool, StoreError> {
        let encoded = match snapshot {
            Some(snapshot) => {
                let encoded = serde_json::to_string(&snapshot)
                    .map_err(|_| StoreError("Cannot encode memory snapshot.".into()))?;
                if encoded.len() > 64 * 1024 {
                    return Err(StoreError(
                        "Memory snapshot exceeded its size limit.".into(),
                    ));
                }
                Some(encoded)
            }
            None => None,
        };
        self.call(move |connection| {
            Ok(connection.execute(
                "UPDATE runs SET memory_snapshot_json=?2 WHERE id=?1",
                params![run_id, encoded],
            )? == 1)
        })
        .await
    }

    pub async fn memory_snapshot_for_run(
        &self,
        run_id: String,
    ) -> Result<Option<MemorySnapshot>, StoreError> {
        self.call(move |connection| {
            let encoded: Option<Option<String>> = connection
                .query_row(
                    "SELECT memory_snapshot_json FROM runs WHERE id=?1",
                    [&run_id],
                    |row| row.get(0),
                )
                .optional()?;
            let Some(encoded) = encoded else {
                return Err(StoreError("Generation run was not found.".into()));
            };
            encoded
                .map(|value| {
                    serde_json::from_str::<MemorySnapshot>(&value)
                        .map_err(|_| StoreError("Stored memory snapshot is invalid.".into()))
                })
                .transpose()
        })
        .await
    }

    pub async fn rebuild_memory_index(&self) -> Result<(), StoreError> {
        self.call(|connection| {
            let transaction =
                connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            rebuild_memory_fts(&transaction)?;
            transaction.commit()?;
            Ok(())
        })
        .await
    }

    pub async fn delete_memories_from_conversation(
        &self,
        conversation_id: String,
    ) -> Result<usize, StoreError> {
        self.call(move |connection| {
            Ok(connection.execute(
                "DELETE FROM memories WHERE source_conversation_id=?1",
                [&conversation_id],
            )?)
        })
        .await
    }

    /// Thin compatibility wrapper over [`Self::update_folder`].
    pub async fn set_folder_memory_mode(
        &self,
        folder_id: String,
        mode: String,
    ) -> Result<Option<FolderRecord>, StoreError> {
        self.update_folder(folder_id, None, None, None, None, None, Some(mode))
            .await
    }

    /// Patch any project identity, instruction, or memory field. Only the
    /// provided fields change; validation happens before the transaction so a
    /// rejected patch never writes a partial row.
    #[allow(clippy::too_many_arguments)]
    pub async fn update_folder(
        &self,
        id: String,
        name: Option<String>,
        pinned: Option<bool>,
        icon: Option<String>,
        color: Option<String>,
        instructions: Option<String>,
        memory_mode: Option<String>,
    ) -> Result<Option<FolderRecord>, StoreError> {
        let name = match name {
            Some(raw) => {
                let trimmed = raw.trim().to_owned();
                if trimmed.is_empty() || trimmed.len() > MAX_PROJECT_NAME_BYTES {
                    return Err(StoreError(PROJECT_NAME_INVALID.into()));
                }
                Some(trimmed)
            }
            None => None,
        };
        if let Some(icon) = icon.as_deref()
            && !valid_project_key(icon)
        {
            return Err(StoreError(PROJECT_ICON_INVALID.into()));
        }
        if let Some(color) = color.as_deref()
            && !valid_project_key(color)
        {
            return Err(StoreError(PROJECT_COLOR_INVALID.into()));
        }
        let instructions = match instructions {
            Some(raw) => {
                let trimmed = trimmed_instruction(&raw);
                if trimmed
                    .as_ref()
                    .is_some_and(|text| text.len() > MAX_PROJECT_INSTRUCTIONS_BYTES)
                {
                    return Err(StoreError(PROJECT_INSTRUCTIONS_INVALID.into()));
                }
                Some(trimmed)
            }
            None => None,
        };
        if let Some(mode) = memory_mode.as_deref()
            && !FOLDER_MEMORY_MODES.contains(&mode)
        {
            return Err(StoreError(PROJECT_MEMORY_MODE_INVALID.into()));
        }
        self.call(move |connection| {
            let transaction =
                connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let exists: bool = transaction.query_row(
                "SELECT EXISTS(SELECT 1 FROM folders WHERE id=?1)",
                [&id],
                |row| row.get(0),
            )?;
            if !exists {
                return Ok(None);
            }
            if let Some(name) = name.as_deref() {
                let duplicate: bool = transaction.query_row(
                    "SELECT EXISTS(SELECT 1 FROM folders WHERE name=?1 AND id<>?2)",
                    params![name, id],
                    |row| row.get(0),
                )?;
                if duplicate {
                    return Err(StoreError(PROJECT_NAME_DUPLICATE.into()));
                }
                transaction
                    .execute("UPDATE folders SET name=?2 WHERE id=?1", params![id, name])
                    .map_err(|_| StoreError(PROJECT_NAME_DUPLICATE.into()))?;
            }
            if let Some(pinned) = pinned {
                transaction.execute(
                    "UPDATE folders SET pinned=?2 WHERE id=?1",
                    params![id, i64::from(pinned)],
                )?;
            }
            if let Some(icon) = icon.as_deref() {
                transaction.execute("UPDATE folders SET icon=?2 WHERE id=?1", params![id, icon])?;
            }
            if let Some(color) = color.as_deref() {
                transaction.execute(
                    "UPDATE folders SET color=?2 WHERE id=?1",
                    params![id, color],
                )?;
            }
            if let Some(value) = instructions.as_ref() {
                transaction.execute(
                    "UPDATE folders SET instructions=?2 WHERE id=?1",
                    params![id, value.as_deref()],
                )?;
            }
            if let Some(mode) = memory_mode.as_deref() {
                transaction.execute(
                    "UPDATE folders SET memory_mode=?2 WHERE id=?1",
                    params![id, mode],
                )?;
            }
            let folder = transaction
                .query_row(
                    &format!("SELECT {FOLDER_COLUMNS} FROM folders WHERE id=?1"),
                    [&id],
                    row_folder,
                )
                .optional()?;
            transaction.commit()?;
            Ok(folder)
        })
        .await
    }

    /// Delete a project. Conversations survive and become unfiled; project
    /// memories and the project summary cascade. Memory jobs are kept so the
    /// worker can settle them as skipped.
    pub async fn delete_folder(&self, id: String) -> Result<bool, StoreError> {
        self.call(move |connection| {
            let transaction =
                connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let exists: bool = transaction.query_row(
                "SELECT EXISTS(SELECT 1 FROM folders WHERE id=?1)",
                [&id],
                |row| row.get(0),
            )?;
            if !exists {
                return Ok(false);
            }
            // Settle pending extraction before the assignment cascade makes the
            // surviving chats look global. Without this, a queued job would
            // promote project text into global memory after the project is gone.
            // Jobs are kept, only their state changes.
            transaction.execute(
                "UPDATE memory_jobs SET state='cancelled',last_error=?2,updated_at_ms=?3
                 WHERE state IN ('queued','running') AND conversation_id IN
                 (SELECT conversation_id FROM conversation_folders WHERE folder_id=?1)",
                params![id, PROJECT_DELETED, now_ms()],
            )?;
            transaction.execute("DELETE FROM folders WHERE id=?1", [&id])?;
            transaction.commit()?;
            Ok(true)
        })
        .await
    }

    pub async fn folder_memory_mode(
        &self,
        folder_id: String,
    ) -> Result<Option<String>, StoreError> {
        self.call(move |connection| {
            Ok(connection
                .query_row(
                    "SELECT memory_mode FROM folders WHERE id=?1",
                    [&folder_id],
                    |row| row.get::<_, String>(0),
                )
                .optional()?)
        })
        .await
    }

    pub async fn conversation_memory_enabled(
        &self,
        conversation_id: String,
    ) -> Result<Option<bool>, StoreError> {
        self.call(move |connection| {
            let flag: Option<i64> = connection
                .query_row(
                    "SELECT memory_enabled FROM conversations WHERE id=?1",
                    [&conversation_id],
                    |row| row.get(0),
                )
                .optional()?;
            Ok(flag.map(|value| value != 0))
        })
        .await
    }

    pub async fn branch_tip_message(
        &self,
        conversation_id: String,
        branch_id: String,
    ) -> Result<Option<String>, StoreError> {
        self.call(move |connection| {
            Ok(connection
                .query_row(
                    "SELECT tip_message_id FROM branches WHERE id=?1 AND conversation_id=?2",
                    params![branch_id, conversation_id],
                    |row| row.get::<_, Option<String>>(0),
                )
                .optional()?
                .flatten())
        })
        .await
    }

    /// Bounded row counts for diagnostics and zero-trace privacy tests.
    pub async fn table_counts(&self) -> Result<std::collections::HashMap<String, i64>, StoreError> {
        self.call(|connection| {
            let mut counts = std::collections::HashMap::new();
            for table in [
                "conversations",
                "branches",
                "messages",
                "runs",
                "run_events",
                "folders",
                "conversation_folders",
                "conversation_drafts",
                "attachments",
                "message_attachments",
                "web_evidence",
                "run_evidence",
                "memories",
                "memory_entities",
                "conversation_summaries",
                "project_summaries",
                "memory_jobs",
                "message_fts",
                "memory_fts",
            ] {
                let count: i64 =
                    connection.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                        row.get(0)
                    })?;
                counts.insert(table.to_owned(), count);
            }
            Ok(counts)
        })
        .await
    }

    pub async fn memory_counts(&self) -> Result<(i64, i64), StoreError> {
        self.call(|connection| {
            Ok(connection.query_row(
                "SELECT (SELECT count(*) FROM memories WHERE scope='global'),(SELECT count(*) FROM memories WHERE scope='project')",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?)
        })
        .await
    }

    pub async fn conversation_summary(
        &self,
        conversation_id: String,
        branch_id: String,
    ) -> Result<Option<ConversationSummaryRecord>, StoreError> {
        self.call(move |connection| {
            Ok(connection
                .query_row(
                    "SELECT conversation_id,branch_id,through_message_id,summary,version,updated_at_ms FROM conversation_summaries WHERE conversation_id=?1 AND branch_id=?2",
                    params![conversation_id, branch_id],
                    |row| {
                        Ok(ConversationSummaryRecord {
                            conversation_id: row.get(0)?,
                            branch_id: row.get(1)?,
                            through_message_id: row.get(2)?,
                            summary: row.get(3)?,
                            version: row.get(4)?,
                            updated_at_ms: row.get(5)?,
                        })
                    },
                )
                .optional()?)
        })
        .await
    }

    pub async fn upsert_conversation_summary(
        &self,
        conversation_id: String,
        branch_id: String,
        through_message_id: Option<String>,
        summary: String,
    ) -> Result<ConversationSummaryRecord, StoreError> {
        let summary = summary.trim().to_owned();
        if summary.is_empty() || summary.len() > 4096 {
            return Err(StoreError(
                "Conversation summary must contain 1 to 4096 bytes.".into(),
            ));
        }
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let now = now_ms();
            transaction.execute("INSERT INTO conversation_summaries(conversation_id,branch_id,through_message_id,summary,version,updated_at_ms) VALUES(?1,?2,?3,?4,1,?5) ON CONFLICT(conversation_id,branch_id) DO UPDATE SET through_message_id=excluded.through_message_id,summary=excluded.summary,version=conversation_summaries.version+1,updated_at_ms=excluded.updated_at_ms", params![conversation_id, branch_id, through_message_id, summary, now])?;
            let record = transaction.query_row(
                "SELECT conversation_id,branch_id,through_message_id,summary,version,updated_at_ms FROM conversation_summaries WHERE conversation_id=?1 AND branch_id=?2",
                params![conversation_id, branch_id],
                |row| {
                    Ok(ConversationSummaryRecord {
                        conversation_id: row.get(0)?,
                        branch_id: row.get(1)?,
                        through_message_id: row.get(2)?,
                        summary: row.get(3)?,
                        version: row.get(4)?,
                        updated_at_ms: row.get(5)?,
                    })
                },
            )?;
            transaction.commit()?;
            Ok(record)
        })
        .await
    }

    pub async fn project_summary(
        &self,
        folder_id: String,
    ) -> Result<Option<ProjectSummaryRecord>, StoreError> {
        self.call(move |connection| {
            Ok(connection
                .query_row(
                    "SELECT folder_id,summary,source_version,updated_at_ms FROM project_summaries WHERE folder_id=?1",
                    [&folder_id],
                    |row| {
                        Ok(ProjectSummaryRecord {
                            folder_id: row.get(0)?,
                            summary: row.get(1)?,
                            source_version: row.get(2)?,
                            updated_at_ms: row.get(3)?,
                        })
                    },
                )
                .optional()?)
        })
        .await
    }

    pub async fn upsert_project_summary(
        &self,
        folder_id: String,
        summary: String,
    ) -> Result<ProjectSummaryRecord, StoreError> {
        let summary = summary.trim().to_owned();
        if summary.is_empty() || summary.len() > 6144 {
            return Err(StoreError(
                "Project summary must contain 1 to 6144 bytes.".into(),
            ));
        }
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let now = now_ms();
            transaction.execute("INSERT INTO project_summaries(folder_id,summary,source_version,updated_at_ms) VALUES(?1,?2,1,?3) ON CONFLICT(folder_id) DO UPDATE SET summary=excluded.summary,source_version=project_summaries.source_version+1,updated_at_ms=excluded.updated_at_ms", params![folder_id, summary, now])?;
            let record = transaction.query_row(
                "SELECT folder_id,summary,source_version,updated_at_ms FROM project_summaries WHERE folder_id=?1",
                [&folder_id],
                |row| {
                    Ok(ProjectSummaryRecord {
                        folder_id: row.get(0)?,
                        summary: row.get(1)?,
                        source_version: row.get(2)?,
                        updated_at_ms: row.get(3)?,
                    })
                },
            )?;
            transaction.commit()?;
            Ok(record)
        })
        .await
    }

    pub async fn memory_auto_capture(&self) -> Result<bool, StoreError> {
        self.setting_flag("memory_auto_capture", true).await
    }

    pub async fn set_memory_auto_capture(&self, enabled: bool) -> Result<(), StoreError> {
        self.set_setting_flag("memory_auto_capture", enabled).await
    }

    pub async fn memory_sensitive_auto_capture(&self) -> Result<bool, StoreError> {
        self.setting_flag("memory_sensitive_auto_capture", false)
            .await
    }

    pub async fn set_memory_sensitive_auto_capture(&self, enabled: bool) -> Result<(), StoreError> {
        self.set_setting_flag("memory_sensitive_auto_capture", enabled)
            .await
    }

    async fn setting_flag(&self, key: &'static str, fallback: bool) -> Result<bool, StoreError> {
        self.call(move |connection| {
            let value: Option<String> = connection
                .query_row(
                    "SELECT value FROM app_settings WHERE key=?1",
                    [key],
                    |row| row.get(0),
                )
                .optional()?;
            Ok(match value.as_deref() {
                Some("1") => true,
                Some("0") => false,
                _ => fallback,
            })
        })
        .await
    }

    async fn set_setting_flag(&self, key: &'static str, enabled: bool) -> Result<(), StoreError> {
        self.call(move |connection| {
            connection.execute(
                "INSERT INTO app_settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                params![key, if enabled { "1" } else { "0" }],
            )?;
            Ok(())
        })
        .await
    }

    async fn setting_string(
        &self,
        key: &'static str,
        fallback: &'static str,
    ) -> Result<String, StoreError> {
        self.call(move |connection| {
            let value: Option<String> = connection
                .query_row(
                    "SELECT value FROM app_settings WHERE key=?1",
                    [key],
                    |row| row.get(0),
                )
                .optional()?;
            Ok(value
                .filter(|value| !value.trim().is_empty())
                .unwrap_or_else(|| fallback.to_owned()))
        })
        .await
    }

    async fn setting_u64(&self, key: &'static str, fallback: u64) -> Result<u64, StoreError> {
        self.call(move |connection| {
            let value: Option<String> = connection
                .query_row(
                    "SELECT value FROM app_settings WHERE key=?1",
                    [key],
                    |row| row.get(0),
                )
                .optional()?;
            Ok(value
                .and_then(|value| value.trim().parse::<u64>().ok())
                .unwrap_or(fallback))
        })
        .await
    }

    async fn set_setting_string(&self, key: &'static str, value: String) -> Result<(), StoreError> {
        self.call(move |connection| {
            connection.execute(
                "INSERT INTO app_settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                params![key, value],
            )?;
            Ok(())
        })
        .await
    }

    async fn set_setting_u64(&self, key: &'static str, value: u64) -> Result<(), StoreError> {
        self.call(move |connection| {
            connection.execute(
                "INSERT INTO app_settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                params![key, value.to_string()],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn enqueue_memory_job(&self, input: NewMemoryJob) -> Result<MemoryJob, StoreError> {
        if input.conversation_id.is_empty()
            || input.branch_id.is_empty()
            || input.through_message_id.is_empty()
            || input.model_connection_id.is_empty()
            || input.model_id.is_empty()
        {
            return Err(StoreError("Invalid memory extraction job.".into()));
        }
        let idempotency_key = memory_content_hash(
            &input.conversation_id,
            &format!("{}|{}", input.branch_id, input.through_message_id),
        );
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            if let Some(existing) = transaction
                .query_row(
                    "SELECT id FROM memory_jobs WHERE idempotency_key=?1",
                    [&idempotency_key],
                    |row| row.get::<_, String>(0),
                )
                .optional()?
            {
                let job = load_memory_job(&transaction, &existing)?
                    .ok_or_else(|| StoreError("Memory job disappeared.".into()))?;
                transaction.commit()?;
                return Ok(job);
            }
            let now = now_ms();
            let coalesced: Option<String> = transaction
                .query_row(
                    "SELECT id FROM memory_jobs WHERE conversation_id=?1 AND state IN ('queued','running') ORDER BY created_at_ms LIMIT 1",
                    [&input.conversation_id],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(existing) = coalesced {
                let next_attempt = (now + 90_000).min(
                    transaction.query_row(
                        "SELECT first_queued_at_ms + 600000 FROM memory_jobs WHERE id=?1",
                        [&existing],
                        |row| row.get::<_, i64>(0),
                    )?,
                );
                transaction.execute(
                    "UPDATE memory_jobs SET branch_id=?2,through_message_id=?3,run_id=?4,model_connection_id=?5,model_id=?6,next_attempt_at_ms=?7,updated_at_ms=?8,idempotency_key=?9 WHERE id=?1",
                    params![existing, input.branch_id, input.through_message_id, input.run_id, input.model_connection_id, input.model_id, next_attempt, now, idempotency_key],
                )?;
                let job = load_memory_job(&transaction, &existing)?
                    .ok_or_else(|| StoreError("Memory job disappeared.".into()))?;
                transaction.commit()?;
                return Ok(job);
            }
            transaction.execute(
                "INSERT INTO memory_jobs(id,conversation_id,branch_id,through_message_id,run_id,model_connection_id,model_id,state,attempts,idempotency_key,next_attempt_at_ms,first_queued_at_ms,last_error,created_at_ms,updated_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,'queued',0,?8,?9,?9,NULL,?9,?9)",
                params![
                    Uuid::new_v4().to_string(),
                    input.conversation_id,
                    input.branch_id,
                    input.through_message_id,
                    input.run_id,
                    input.model_connection_id,
                    input.model_id,
                    idempotency_key,
                    now + 90_000
                ],
            )?;
            let id: String = transaction.query_row(
                "SELECT id FROM memory_jobs WHERE idempotency_key=?1",
                [&idempotency_key],
                |row| row.get(0),
            )?;
            let job = load_memory_job(&transaction, &id)?
                .ok_or_else(|| StoreError("Memory job disappeared.".into()))?;
            transaction.commit()?;
            Ok(job)
        })
        .await
    }

    pub async fn due_memory_jobs(&self, limit: usize) -> Result<Vec<MemoryJob>, StoreError> {
        let limit = limit.clamp(1, 8) as i64;
        self.call(move |connection| {
            let now = now_ms();
            let mut statement = connection.prepare("SELECT id,conversation_id,branch_id,through_message_id,run_id,model_connection_id,model_id,state,attempts,idempotency_key,next_attempt_at_ms,first_queued_at_ms,last_error,created_at_ms,updated_at_ms FROM memory_jobs WHERE state='queued' AND next_attempt_at_ms<=?1 ORDER BY next_attempt_at_ms,created_at_ms LIMIT ?2")?;
            Ok(statement
                .query_map(params![now, limit], row_memory_job)?
                .collect::<Result<Vec<_>, _>>()?)
        })
        .await
    }

    pub async fn claim_memory_job(&self, id: String) -> Result<Option<MemoryJob>, StoreError> {
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let changed = transaction.execute(
                "UPDATE memory_jobs SET state='running',attempts=attempts+1,updated_at_ms=?2 WHERE id=?1 AND state='queued'",
                params![id, now_ms()],
            )?;
            let job = if changed == 1 {
                load_memory_job(&transaction, &id)?
            } else {
                None
            };
            transaction.commit()?;
            Ok(job)
        })
        .await
    }

    pub async fn finish_memory_job(
        &self,
        id: String,
        state: String,
        error: Option<String>,
    ) -> Result<(), StoreError> {
        if !matches!(state.as_str(), "done" | "failed" | "cancelled") {
            return Err(StoreError("Invalid terminal memory job state.".into()));
        }
        let error = bounded_optional(error, 500)?;
        self.call(move |connection| {
            connection.execute(
                "UPDATE memory_jobs SET state=?2,last_error=?3,updated_at_ms=?4 WHERE id=?1",
                params![id, state, error, now_ms()],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn retry_memory_job(
        &self,
        id: String,
        error: Option<String>,
    ) -> Result<(), StoreError> {
        let error = bounded_optional(error, 500)?;
        self.call(move |connection| {
            let attempts: i64 = connection.query_row(
                "SELECT attempts FROM memory_jobs WHERE id=?1",
                [&id],
                |row| row.get(0),
            )?;
            let now = now_ms();
            if attempts >= 3 {
                connection.execute(
                    "UPDATE memory_jobs SET state='failed',last_error=?2,updated_at_ms=?3 WHERE id=?1",
                    params![id, error, now],
                )?;
            } else {
                let backoff = 30_000_i64 << (attempts.max(1) as u32);
                connection.execute(
                    "UPDATE memory_jobs SET state='queued',last_error=?2,next_attempt_at_ms=?3,updated_at_ms=?4 WHERE id=?1",
                    params![id, error, now + backoff.min(300_000), now],
                )?;
            }
            Ok(())
        })
        .await
    }

    pub async fn recover_memory_jobs(&self) -> Result<(), StoreError> {
        self.call(|connection| {
            let now = now_ms();
            connection.execute(
                "UPDATE memory_jobs SET state=CASE WHEN attempts>=3 THEN 'failed' ELSE 'queued' END,next_attempt_at_ms=?1,updated_at_ms=?1 WHERE state='running'",
                [now],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn cancel_memory_jobs_for_conversation(
        &self,
        conversation_id: String,
    ) -> Result<usize, StoreError> {
        self.call(move |connection| {
            Ok(connection.execute(
                "UPDATE memory_jobs SET state='cancelled',updated_at_ms=?2 WHERE conversation_id=?1 AND state IN ('queued','running')",
                params![conversation_id, now_ms()],
            )?)
        })
        .await
    }

    pub async fn memory_job_counts(
        &self,
    ) -> Result<std::collections::HashMap<String, i64>, StoreError> {
        self.call(|connection| {
            let mut statement =
                connection.prepare("SELECT state,count(*) FROM memory_jobs GROUP BY state")?;
            let rows = statement.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })?;
            Ok(rows.collect::<Result<std::collections::HashMap<_, _>, _>>()?)
        })
        .await
    }

    pub async fn apply_memory_candidates(
        &self,
        scope: String,
        folder_id: Option<String>,
        candidates: Vec<MemoryCandidate>,
    ) -> Result<(Vec<MemoryItem>, Vec<String>), StoreError> {
        if !MEMORY_SCOPES.contains(&scope.as_str())
            || (scope == "global" && folder_id.is_some())
            || (scope == "project" && folder_id.as_deref().is_none_or(str::is_empty))
        {
            return Err(StoreError("Invalid memory candidate scope.".into()));
        }
        for candidate in &candidates {
            validate_new_memory(&candidate.memory)?;
            if candidate.memory.scope != scope {
                return Err(StoreError(
                    "Memory candidate scope did not match its batch.".into(),
                ));
            }
        }
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let now = now_ms();
            let mut created = Vec::new();
            let mut superseded = Vec::new();
            for candidate in candidates {
                let input = candidate.memory;
                let title = input.title.trim().to_owned();
                let content = input.content.trim().to_owned();
                let content_hash = memory_content_hash(&title, &content);
                let duplicate: bool = transaction.query_row(
                    "SELECT EXISTS(SELECT 1 FROM memories WHERE scope=?1 AND ((folder_id IS NULL AND ?2 IS NULL) OR folder_id=?2) AND content_hash=?3 AND status='active')",
                    params![scope, folder_id, content_hash],
                    |row| row.get(0),
                )?;
                if duplicate {
                    continue;
                }
                let entities = normalize_memory_entities(&input.entities)?;
                let id = Uuid::new_v4().to_string();
                transaction.execute("INSERT INTO memories(id,scope,folder_id,kind,title,content,retrieval_keys,confidence,importance,sensitivity,pinned,origin,status,valid_from_ms,valid_to_ms,superseded_by,source_conversation_id,source_message_id,source_run_id,source_label,source_excerpt,created_at_ms,updated_at_ms,last_used_at_ms,use_count,user_edited,content_hash) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,'active',?13,NULL,NULL,?14,?15,?16,?17,?18,?13,?13,NULL,0,0,?19)", params![id, scope, folder_id, input.kind, title, content, input.retrieval_keys.unwrap_or_default().trim().to_owned(), input.confidence.unwrap_or(0.8).clamp(0.0,1.0), input.importance.unwrap_or(3).clamp(1,5), input.sensitivity.unwrap_or_else(|| "normal".into()), i64::from(input.pinned.unwrap_or(false)), input.origin.unwrap_or_else(|| "inferred".into()), now, input.source_conversation_id, input.source_message_id, input.source_run_id, input.source_label, input.source_excerpt, content_hash])?;
                insert_memory_entities(&transaction, &id, &entities)?;
                if let Some(target) = candidate.supersede_id {
                    let protect: Option<i64> = transaction
                        .query_row(
                            "SELECT user_edited FROM memories WHERE id=?1 AND status='active' AND scope=?2 AND ((folder_id IS NULL AND ?3 IS NULL) OR folder_id=?3)",
                            params![target, scope, folder_id],
                            |row| row.get(0),
                        )
                        .optional()?;
                    if protect == Some(0) {
                        transaction.execute(
                            "UPDATE memories SET status='superseded',valid_to_ms=?2,superseded_by=?3,updated_at_ms=?2 WHERE id=?1",
                            params![target, now, id],
                        )?;
                        superseded.push(target);
                    }
                }
                if let Some(item) = load_memory_tx(&transaction, &id)? {
                    created.push(item);
                }
            }
            transaction.commit()?;
            Ok((created, superseded))
        })
        .await
    }

    pub async fn update_conversation_organization(
        &self,
        id: String,
        pinned: Option<bool>,
        archived: Option<bool>,
        folder_id: Option<Option<String>>,
    ) -> Result<bool, StoreError> {
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let exists: bool = transaction.query_row("SELECT EXISTS(SELECT 1 FROM conversations WHERE id=?1)", [&id], |row| row.get(0))?;
            if !exists { return Ok(false); }
            if let Some(pinned) = pinned { transaction.execute("UPDATE conversations SET pinned=?2,updated_at_ms=?3 WHERE id=?1", params![id,pinned,now_ms()])?; }
            if let Some(archived) = archived { transaction.execute("UPDATE conversations SET archived=?2,updated_at_ms=?3 WHERE id=?1", params![id,archived,now_ms()])?; }
            if let Some(folder_id) = folder_id {
                transaction.execute("DELETE FROM conversation_folders WHERE conversation_id=?1", [&id])?;
                if let Some(folder_id) = folder_id {
                    transaction.execute("INSERT INTO conversation_folders(conversation_id,folder_id) VALUES(?1,?2)", params![id,folder_id]).map_err(|_| StoreError("Folder was not found.".into()))?;
                }
            }
            transaction.commit()?;
            Ok(true)
        }).await
    }

    pub async fn list_folders(&self) -> Result<Vec<FolderRecord>, StoreError> {
        self.call(|connection| {
            let mut statement = connection.prepare(&format!(
                "SELECT {FOLDER_COLUMNS} FROM folders ORDER BY pinned DESC,name COLLATE NOCASE,id"
            ))?;
            statement
                .query_map([], row_folder)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(Into::into)
        })
        .await
    }

    pub async fn create_folder(&self, name: String) -> Result<FolderRecord, StoreError> {
        let name = name.trim().to_owned();
        if name.is_empty() || name.len() > MAX_PROJECT_NAME_BYTES {
            return Err(StoreError(PROJECT_NAME_INVALID.into()));
        }
        self.call(move |connection| {
            let folder = FolderRecord {
                id: Uuid::new_v4().to_string(),
                name,
                created_at_ms: now_ms(),
                memory_mode: "project_only".into(),
                pinned: false,
                icon: DEFAULT_PROJECT_ICON.into(),
                color: DEFAULT_PROJECT_COLOR.into(),
                instructions: None,
            };
            connection
                .execute(
                    "INSERT INTO folders(id,name,created_at_ms) VALUES(?1,?2,?3)",
                    params![folder.id, folder.name, folder.created_at_ms],
                )
                .map_err(|_| StoreError(PROJECT_NAME_DUPLICATE.into()))?;
            Ok(folder)
        })
        .await
    }

    pub async fn save_draft(
        &self,
        conversation_id: String,
        content: String,
    ) -> Result<ConversationDraft, StoreError> {
        if content.len() > 1024 * 1024 {
            return Err(StoreError("Draft exceeds the 1 MiB limit.".into()));
        }
        self.call(move |connection| {
            let now = now_ms();
            connection.execute("INSERT INTO conversation_drafts(conversation_id,content,updated_at_ms) VALUES(?1,?2,?3) ON CONFLICT(conversation_id) DO UPDATE SET content=excluded.content,updated_at_ms=excluded.updated_at_ms", params![conversation_id,content,now])?;
            Ok(ConversationDraft { conversation_id,content,updated_at_ms:now })
        }).await
    }

    pub async fn get_draft(
        &self,
        conversation_id: String,
    ) -> Result<Option<ConversationDraft>, StoreError> {
        self.call(move |connection| Ok(connection.query_row("SELECT conversation_id,content,updated_at_ms FROM conversation_drafts WHERE conversation_id=?1", [&conversation_id], |row| Ok(ConversationDraft { conversation_id:row.get(0)?,content:row.get(1)?,updated_at_ms:row.get(2)? })).optional()?)).await
    }

    pub async fn clear_draft(&self, conversation_id: String) -> Result<(), StoreError> {
        self.call(move |connection| {
            connection.execute(
                "DELETE FROM conversation_drafts WHERE conversation_id=?1",
                [&conversation_id],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn export_bundle(&self) -> Result<ExportBundle, StoreError> {
        self.call(|connection| {
            let transaction = connection.unchecked_transaction()?;
            let mut conversations_stmt = transaction.prepare("SELECT c.id,c.title,c.created_at_ms,c.updated_at_ms,c.selected_branch_id,c.archived,c.pinned,(SELECT folder_id FROM conversation_folders WHERE conversation_id=c.id),(SELECT f.name FROM conversation_folders cf JOIN folders f ON f.id=cf.folder_id WHERE cf.conversation_id=c.id),c.instructions,c.model_web_search,c.memory_enabled,c.model_ui,c.model_plugins,c.title_is_manual FROM conversations c ORDER BY c.created_at_ms,c.id")?;
            let conversations = conversations_stmt.query_map([], |row| Ok(PortableConversation { conversation:row_conversation(row)?,title_is_manual:row.get::<_,i64>(14)? != 0 }))?.collect::<Result<Vec<_>,_>>()?;
            drop(conversations_stmt);
            let mut branches_stmt = transaction.prepare("SELECT id,conversation_id,name,tip_message_id,created_at_ms,parent_branch_id,fork_message_id FROM branches ORDER BY created_at_ms,id")?;
            let branches = branches_stmt.query_map([], row_branch)?.collect::<Result<Vec<_>,_>>()?;
            drop(branches_stmt);
            let mut messages_stmt = transaction.prepare("SELECT id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms FROM messages ORDER BY created_at_ms,id")?;
            let messages = messages_stmt.query_map([], row_message)?.collect::<Result<Vec<_>,_>>()?;
            drop(messages_stmt);
            let mut run_ids_stmt = transaction.prepare("SELECT id FROM runs ORDER BY created_at_ms,id")?;
            let run_ids = run_ids_stmt.query_map([], |row| row.get::<_,String>(0))?.collect::<Result<Vec<_>,_>>()?;
            drop(run_ids_stmt);
            let mut runs = Vec::with_capacity(run_ids.len());
            for run_id in run_ids { runs.push(load_run(&transaction, &run_id)?.ok_or_else(|| StoreError("Stored run disappeared during export.".into()))?); }
            let mut events_stmt = transaction.prepare("SELECT event_json FROM run_events ORDER BY run_id,sequence")?;
            let events = events_stmt.query_map([], |row| row.get::<_,String>(0))?.map(|row| serde_json::from_str(&row?).map_err(|_| rusqlite::Error::InvalidQuery)).collect::<Result<Vec<GenerationEvent>,_>>()?;
            drop(events_stmt);
            let mut folders_stmt = transaction.prepare(&format!("SELECT {FOLDER_COLUMNS} FROM folders ORDER BY name,id"))?;
            let folders = folders_stmt.query_map([], row_folder)?.collect::<Result<Vec<_>,_>>()?;
            drop(folders_stmt);
            let mut assignments_stmt = transaction.prepare("SELECT conversation_id,folder_id FROM conversation_folders ORDER BY conversation_id")?;
            let folder_assignments = assignments_stmt.query_map([], |row| Ok(FolderAssignment { conversation_id:row.get(0)?,folder_id:row.get(1)? }))?.collect::<Result<Vec<_>,_>>()?;
            drop(assignments_stmt);
            let memories = load_all_memories(&transaction)?;
            let mut snapshots_stmt = transaction.prepare("SELECT message_id,widget_id,spec_sha256,columns_json,rows_json,row_count,truncated,computed_at_ms FROM message_widget_snapshots ORDER BY message_id,widget_id")?;
            let widget_snapshots = snapshots_stmt
                .query_map([], row_widget_snapshot)?
                .collect::<Result<Vec<_>, _>>()?;
            drop(snapshots_stmt);
            transaction.commit()?;
            // 5 is the Tier 3 format: `widget_ready` events and `widget` parts
            // travel in the existing event/message records, so the version is
            // the only envelope change. Older exports stay at 3/4.
            let has_widget_data = events
                .iter()
                .any(|event| matches!(event.event, GenerationEventKind::WidgetReady { .. }))
                || messages
                    .iter()
                    .any(|message| content_has_widget_part(&message.content_json));
            // 6 is the project-identity format: pin, icon, color, project
            // instructions, and the per-run project snapshot. It is selected
            // only when that data is present so untouched bundles stay at 3/4/5.
            let has_project_data = folders.iter().any(|folder| {
                folder.pinned
                    || folder.icon != DEFAULT_PROJECT_ICON
                    || folder.color != DEFAULT_PROJECT_COLOR
                    || folder.instructions.is_some()
            }) || runs
                .iter()
                .any(|run| run.project_instructions_snapshot.is_some());
            let format_version = if has_project_data {
                6
            } else if has_widget_data {
                5
            } else if widget_snapshots.is_empty() {
                3
            } else {
                4
            };
            let data = ExportData { format_version,conversations,branches,messages,runs,events,folders,folder_assignments,memories,widget_snapshots };
            let sha256 = checksum(&data)?;
            Ok(ExportBundle { format_version,sha256,data })
        }).await
    }

    pub async fn import_bundle(
        &self,
        bundle: ExportBundle,
        mode: ImportMode,
        dry_run: bool,
    ) -> Result<ImportPreview, StoreError> {
        let mut preview = validate_export(&bundle)?;
        let encoded = serde_json::to_vec(&bundle)
            .map_err(|_| StoreError("Cannot validate import data.".into()))?;
        if encoded.len() > 32 * 1024 * 1024 {
            return Err(StoreError("Import exceeds the 32 MiB limit.".into()));
        }
        let format_version = bundle.format_version;
        let data = bundle.data;
        if dry_run {
            preview.existing_id_conflicts = self
                .call(move |connection| {
                    validate_attachment_availability(connection, &data.messages)?;
                    let mut count = 0;
                    for conversation in &data.conversations {
                        let exists: bool = connection.query_row(
                            "SELECT EXISTS(SELECT 1 FROM conversations WHERE id=?1)",
                            [&conversation.conversation.id],
                            |row| row.get(0),
                        )?;
                        if exists {
                            count += 1;
                        }
                    }
                    Ok(count)
                })
                .await?;
            return Ok(preview);
        }
        self.call(move |connection| {
            let transaction=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            transaction.execute_batch("PRAGMA defer_foreign_keys=ON")?;
            validate_attachment_availability(&transaction, &data.messages)?;
            if mode==ImportMode::Replace {
                let active:i64=transaction.query_row("SELECT count(*) FROM runs WHERE status IN ('queued','streaming')",[],|row|row.get(0))?;
                if active>0 { return Err(StoreError("Stop active generations before replacing local conversations.".into())); }
                transaction.execute("DELETE FROM memories",[])?;
                transaction.execute("DELETE FROM conversations",[])?;
                transaction.execute("DELETE FROM folders",[])?;
            }
            let mut folder_ids=read_id_set(&transaction,"folders")?;
            let mut folder_map=HashMap::new();
            for folder in &data.folders {
                let existing:Option<String>=transaction.query_row("SELECT id FROM folders WHERE name=?1",[&folder.name],|row|row.get(0)).optional()?;
                let id=existing.unwrap_or_else(||remap_id(&folder.id,&mut folder_ids));
                folder_ids.insert(id.clone());
                folder_map.insert(folder.id.clone(),id.clone());
                if transaction.query_row::<String,_,_>("SELECT name FROM folders WHERE id=?1",[&id],|row|row.get(0)).optional()?.is_none() {
                    transaction.execute("INSERT INTO folders(id,name,created_at_ms,memory_mode,pinned,icon,color,instructions) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",params![id,folder.name,folder.created_at_ms,folder.memory_mode,i64::from(folder.pinned),folder.icon,folder.color,folder.instructions])?;
                }
            }
            let mut conversation_ids=read_id_set(&transaction,"conversations")?;
            let mut conversation_map=HashMap::new();
            for portable in &data.conversations { conversation_map.insert(portable.conversation.id.clone(),remap_id(&portable.conversation.id,&mut conversation_ids)); }
            let mut branch_ids=read_id_set(&transaction,"branches")?;
            let mut branch_map=HashMap::new();
            for branch in &data.branches { branch_map.insert(branch.id.clone(),remap_id(&branch.id,&mut branch_ids)); }
            let mut message_ids=read_id_set(&transaction,"messages")?;
            let mut message_map=HashMap::new();
            for message in &data.messages { message_map.insert(message.id.clone(),remap_id(&message.id,&mut message_ids)); }
            let mut run_ids=read_id_set(&transaction,"runs")?;
            let mut run_map=HashMap::new();
            for run in &data.runs { run_map.insert(run.id.clone(),remap_id(&run.id,&mut run_ids)); }
            for portable in &data.conversations {
                let c=&portable.conversation;
                let id=&conversation_map[&c.id];
                let selected=&branch_map[&c.selected_branch_id];
                let instructions = c.instructions.as_deref().filter(|value| !value.is_empty());
                let model_web_search = i64::from(c.model_web_search);
                let memory_enabled = i64::from(c.memory_enabled);
                let model_ui = i64::from(c.model_ui);
                let model_plugins = i64::from(c.model_plugins);
                transaction.execute("INSERT INTO conversations(id,title,created_at_ms,updated_at_ms,selected_branch_id,archived,pinned,instructions,model_web_search,memory_enabled,model_ui,title_is_manual,model_plugins) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",params![id,c.title,c.created_at_ms,c.updated_at_ms,selected,c.archived,c.pinned,instructions,model_web_search,memory_enabled,model_ui,portable.title_is_manual,model_plugins])?;
            }
            let mut pending_branches=data.branches.clone();
            let mut inserted_branches=HashSet::new();
            while !pending_branches.is_empty() {
                let count_before=pending_branches.len();
                let mut remain=Vec::new();
                for branch in pending_branches {
                    if branch.parent_branch_id.as_ref().is_some_and(|id| !inserted_branches.contains(id)) { remain.push(branch); continue; }
                    let id=&branch_map[&branch.id];
                    transaction.execute("INSERT INTO branches(id,conversation_id,name,tip_message_id,created_at_ms,parent_branch_id,fork_message_id) VALUES(?1,?2,?3,?4,?5,?6,?7)",params![id,conversation_map[&branch.conversation_id],branch.name,branch.tip_message_id.as_ref().map(|value|message_map[value].clone()),branch.created_at_ms,branch.parent_branch_id.as_ref().map(|value|branch_map[value].clone()),branch.fork_message_id.as_ref().map(|value|message_map[value].clone())])?;
                    inserted_branches.insert(branch.id);
                }
                if remain.len()==count_before { return Err(StoreError("Branch ancestry in import is cyclic or incomplete.".into())); }
                pending_branches=remain;
            }
            let mut pending_messages=data.messages.clone();
            let mut inserted_messages=HashSet::new();
            while !pending_messages.is_empty() {
                let count_before=pending_messages.len();
                let mut remain=Vec::new();
                for message in pending_messages {
                    if message.parent_id.as_ref().is_some_and(|id| !inserted_messages.contains(id)) { remain.push(message); continue; }
                    let id=&message_map[&message.id];
                    let (content_json, _) = sanitize_widget_parts(&message.content_json, format_version);
                    transaction.execute("INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7)",params![id,conversation_map[&message.conversation_id],branch_map[&message.branch_id],message.parent_id.as_ref().map(|value|message_map[value].clone()),message.role,content_json,message.created_at_ms])?;
                    for attachment_id in message_attachment_ids(&message.content_json)? {
                        transaction.execute("INSERT INTO message_attachments(message_id,attachment_id) VALUES(?1,?2)", params![id, attachment_id])?;
                    }
                    inserted_messages.insert(message.id);
                }
                if remain.len()==count_before { return Err(StoreError("Message ancestry in import is cyclic or incomplete.".into())); }
                pending_messages=remain;
            }
            for portable in &data.conversations {
                if let Some(folder_id)=portable.conversation.folder_id.as_ref().and_then(|id|folder_map.get(id)) {
                    transaction.execute("INSERT INTO conversation_folders(conversation_id,folder_id) VALUES(?1,?2)",params![conversation_map[&portable.conversation.id],folder_id])?;
                }
            }
            for run in &data.runs {
                let status=match &run.status { RunStatus::Queued|RunStatus::Streaming=>"interrupted",status=>status.as_str() };
                let last_sequence=run.last_sequence+u64::from(matches!(run.status,RunStatus::Queued|RunStatus::Streaming));
                let instructions_snapshot = run.instructions_snapshot.as_deref();
                let project_instructions_snapshot = run.project_instructions_snapshot.as_deref();
                let memory_snapshot = run.memory_snapshot.as_deref();
                transaction.execute("INSERT INTO runs(id,conversation_id,branch_id,parent_message_id,model_connection_id,model_id,status,last_sequence,partial_text,partial_reasoning,checkpoint_sequence,instructions_snapshot,project_instructions_snapshot,memory_snapshot_json,created_at_ms,updated_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)",params![run_map[&run.id],conversation_map[&run.conversation_id],branch_map[&run.branch_id],run.parent_message_id.as_ref().map(|id|message_map[id].clone()),run.model_connection_id,run.model_id,status,last_sequence as i64,run.partial_text,run.partial_reasoning,last_sequence as i64,instructions_snapshot,project_instructions_snapshot,memory_snapshot,run.created_at_ms,run.updated_at_ms])?;
            }
            let mut imported_events = data
                .events
                .iter()
                .filter(|event| {
                    !matches!(event.event, GenerationEventKind::WidgetReady { .. })
                        || importable_widget_event(event, format_version)
                })
                .cloned()
                .collect::<Vec<_>>();
            for run in &data.runs { if matches!(run.status,RunStatus::Queued|RunStatus::Streaming) { imported_events.push(GenerationEvent { version:GENERATION_EVENT_VERSION,run_id:run.id.clone(),sequence:run.last_sequence+1,event:GenerationEventKind::Interrupted }); } }
            for event in imported_events {
                let run_id=&run_map[&event.run_id];
                let terminal=matches!(&event.event,GenerationEventKind::Completed{..}|GenerationEventKind::Cancelled|GenerationEventKind::Failed{..}|GenerationEventKind::Interrupted);
                let encoded=serde_json::to_string(&GenerationEvent { run_id:run_id.clone(),..event.clone() }).map_err(|_|StoreError("Cannot encode imported event.".into()))?;
                transaction.execute("INSERT INTO run_events(run_id,sequence,version,event_json,terminal,created_at_ms) VALUES(?1,?2,?3,?4,?5,?6)",params![run_id,event.sequence as i64,event.version,encoded,terminal,now_ms()])?;
            }
            for assignment in &data.folder_assignments { transaction.execute("INSERT OR REPLACE INTO conversation_folders(conversation_id,folder_id) VALUES(?1,?2)",params![conversation_map[&assignment.conversation_id],folder_map[&assignment.folder_id]])?; }
            let mut memory_ids=read_id_set(&transaction,"memories")?;
            let mut memory_map=HashMap::new();
            for memory in &data.memories { memory_map.insert(memory.id.clone(),remap_id(&memory.id,&mut memory_ids)); }
            for memory in &data.memories {
                let folder_id = memory.folder_id.as_ref().and_then(|id| folder_map.get(id)).cloned();
                let source_conversation_id = memory.source_conversation_id.as_ref().and_then(|id| conversation_map.get(id)).cloned();
                let source_message_id = memory.source_message_id.as_ref().and_then(|id| message_map.get(id)).cloned();
                let source_run_id = memory.source_run_id.as_ref().and_then(|id| run_map.get(id)).cloned();
                let content_hash = memory_content_hash(&memory.title, &memory.content);
                transaction.execute("INSERT INTO memories(id,scope,folder_id,kind,title,content,retrieval_keys,confidence,importance,sensitivity,pinned,origin,status,valid_from_ms,valid_to_ms,superseded_by,source_conversation_id,source_message_id,source_run_id,source_label,source_excerpt,created_at_ms,updated_at_ms,last_used_at_ms,use_count,user_edited,content_hash) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,NULL,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25,?26)",params![memory_map[&memory.id],memory.scope,folder_id,memory.kind,memory.title,memory.content,memory.retrieval_keys,memory.confidence,memory.importance,memory.sensitivity,i64::from(memory.pinned),memory.origin,memory.status,memory.valid_from_ms,memory.valid_to_ms,source_conversation_id,source_message_id,source_run_id,memory.source_label,memory.source_excerpt,memory.created_at_ms,memory.updated_at_ms,memory.last_used_at_ms,memory.use_count,i64::from(memory.user_edited),content_hash])?;
                insert_memory_entities(&transaction,&memory_map[&memory.id],&memory.entities)?;
            }
            for memory in &data.memories {
                if let Some(target) = memory.superseded_by.as_ref().and_then(|id| memory_map.get(id)) {
                    transaction.execute("UPDATE memories SET superseded_by=?2 WHERE id=?1",params![memory_map[&memory.id],target])?;
                }
            }
            for snapshot in &data.widget_snapshots {
                let Some(message_id) = message_map.get(&snapshot.message_id) else {
                    continue;
                };
                let (columns_json, rows_json) = validate_widget_snapshot_parts(
                    &snapshot.widget_id,
                    &snapshot.spec_sha256,
                    &snapshot.columns,
                    &snapshot.rows,
                    snapshot.row_count,
                    snapshot.truncated,
                )?;
                transaction.execute("INSERT INTO message_widget_snapshots(message_id,widget_id,spec_sha256,columns_json,rows_json,row_count,truncated,computed_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,?8) ON CONFLICT(message_id,widget_id) DO UPDATE SET spec_sha256=excluded.spec_sha256,columns_json=excluded.columns_json,rows_json=excluded.rows_json,row_count=excluded.row_count,truncated=excluded.truncated,computed_at_ms=excluded.computed_at_ms",
                    params![message_id, snapshot.widget_id, snapshot.spec_sha256, columns_json, rows_json, snapshot.row_count, i64::from(snapshot.truncated), snapshot.computed_at_ms],
                )?;
            }
            rebuild_memory_fts(&transaction)?;
            transaction.commit()?;
            Ok(preview)
        }).await
    }

    pub async fn get_conversation(
        &self,
        id: String,
    ) -> Result<Option<ConversationDetail>, StoreError> {
        self.call(move |connection| {
            let conversation = connection.query_row("SELECT id,title,created_at_ms,updated_at_ms,selected_branch_id,archived,pinned,(SELECT folder_id FROM conversation_folders WHERE conversation_id=conversations.id),(SELECT f.name FROM conversation_folders cf JOIN folders f ON f.id=cf.folder_id WHERE cf.conversation_id=conversations.id),instructions,model_web_search,memory_enabled,model_ui,model_plugins FROM conversations WHERE id=?1", [&id], row_conversation).optional()?;
            let Some(conversation) = conversation else { return Ok(None) };
            let mut statement = connection.prepare("WITH RECURSIVE chain(id,parent_id,conversation_id,branch_id,role,content_json,created_at_ms,depth) AS (SELECT id,parent_id,conversation_id,branch_id,role,content_json,created_at_ms,0 FROM messages WHERE id=(SELECT tip_message_id FROM branches WHERE id=?1) UNION ALL SELECT m.id,m.parent_id,m.conversation_id,m.branch_id,m.role,m.content_json,m.created_at_ms,c.depth+1 FROM messages m JOIN chain c ON m.id=c.parent_id) SELECT id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms FROM chain ORDER BY depth DESC")?;
            let rows = statement.query_map([&conversation.selected_branch_id], row_message)?;
            let messages = rows.collect::<Result<Vec<_>, _>>()?;
            let mut branches_stmt = connection.prepare("SELECT id,conversation_id,name,tip_message_id,created_at_ms,parent_branch_id,fork_message_id FROM branches WHERE conversation_id=?1 ORDER BY created_at_ms,id")?;
            let branches = branches_stmt.query_map([&id], row_branch)?.collect::<Result<Vec<_>, _>>()?;
            Ok(Some(ConversationDetail { conversation, messages, branches }))
        }).await
    }

    /// Load history for an explicit branch. Generation uses the branch captured
    /// by the run, even if the user switches the visible branch mid-stream.
    pub async fn get_conversation_branch(
        &self,
        id: String,
        branch_id: String,
    ) -> Result<Option<ConversationDetail>, StoreError> {
        self.call(move |connection| {
            let mut conversation = connection.query_row("SELECT id,title,created_at_ms,updated_at_ms,selected_branch_id,archived,pinned,(SELECT folder_id FROM conversation_folders WHERE conversation_id=conversations.id),(SELECT f.name FROM conversation_folders cf JOIN folders f ON f.id=cf.folder_id WHERE cf.conversation_id=conversations.id),instructions,model_web_search,memory_enabled,model_ui,model_plugins FROM conversations WHERE id=?1 AND EXISTS(SELECT 1 FROM branches WHERE id=?2 AND conversation_id=?1)", params![id,branch_id], row_conversation).optional()?;
            let Some(mut summary) = conversation.take() else { return Ok(None) };
            summary.selected_branch_id = branch_id.clone();
            let mut statement = connection.prepare("WITH RECURSIVE chain(id,parent_id,conversation_id,branch_id,role,content_json,created_at_ms,depth) AS (SELECT id,parent_id,conversation_id,branch_id,role,content_json,created_at_ms,0 FROM messages WHERE id=(SELECT tip_message_id FROM branches WHERE id=?1) UNION ALL SELECT m.id,m.parent_id,m.conversation_id,m.branch_id,m.role,m.content_json,m.created_at_ms,c.depth+1 FROM messages m JOIN chain c ON m.id=c.parent_id) SELECT id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms FROM chain ORDER BY depth DESC")?;
            let messages = statement.query_map([&branch_id], row_message)?.collect::<Result<Vec<_>, _>>()?;
            let mut branches_stmt = connection.prepare("SELECT id,conversation_id,name,tip_message_id,created_at_ms,parent_branch_id,fork_message_id FROM branches WHERE conversation_id=?1 ORDER BY created_at_ms,id")?;
            let branches = branches_stmt.query_map([&id], row_branch)?.collect::<Result<Vec<_>, _>>()?;
            Ok(Some(ConversationDetail { conversation:summary, messages, branches }))
        }).await
    }

    pub async fn get_message(&self, id: String) -> Result<Option<MessageRecord>, StoreError> {
        self.call(move |connection| {
            Ok(connection
                .query_row(
                    "SELECT id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms FROM messages WHERE id=?1",
                    [&id],
                    row_message,
                )
                .optional()?)
        })
        .await
    }

    /// Upsert a derived computation for one widget. Snapshots are never
    /// provider context, search text, or assistant content.
    pub async fn upsert_widget_snapshot(
        &self,
        input: NewWidgetSnapshot,
    ) -> Result<WidgetSnapshot, StoreError> {
        let (columns_json, rows_json) = validate_widget_snapshot_parts(
            &input.widget_id,
            &input.spec_sha256,
            &input.columns,
            &input.rows,
            input.row_count,
            input.truncated,
        )?;
        if input.message_id.is_empty() || input.message_id.len() > 128 {
            return Err(StoreError("Invalid snapshot message identifier.".into()));
        }
        let computed_at_ms = now_ms();
        self.call(move |connection| {
            connection.execute(
                "INSERT INTO message_widget_snapshots(message_id,widget_id,spec_sha256,columns_json,rows_json,row_count,truncated,computed_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,?8) ON CONFLICT(message_id,widget_id) DO UPDATE SET spec_sha256=excluded.spec_sha256,columns_json=excluded.columns_json,rows_json=excluded.rows_json,row_count=excluded.row_count,truncated=excluded.truncated,computed_at_ms=excluded.computed_at_ms",
                params![input.message_id, input.widget_id, input.spec_sha256, columns_json, rows_json, input.row_count, i64::from(input.truncated), computed_at_ms],
            )?;
            Ok(WidgetSnapshot {
                message_id: input.message_id,
                widget_id: input.widget_id,
                spec_sha256: input.spec_sha256,
                columns: input.columns,
                rows: input.rows,
                row_count: input.row_count,
                truncated: input.truncated,
                computed_at_ms,
            })
        })
        .await
    }

    pub async fn message_widget_snapshots(
        &self,
        message_id: String,
    ) -> Result<Vec<WidgetSnapshot>, StoreError> {
        self.call(move |connection| {
            let mut statement = connection.prepare("SELECT message_id,widget_id,spec_sha256,columns_json,rows_json,row_count,truncated,computed_at_ms FROM message_widget_snapshots WHERE message_id=?1 ORDER BY widget_id")?;
            statement
                .query_map([&message_id], row_widget_snapshot)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(Into::into)
        })
        .await
    }

    pub async fn list_conversation_widget_snapshots(
        &self,
        conversation_id: String,
    ) -> Result<Vec<WidgetSnapshot>, StoreError> {
        self.call(move |connection| {
            let mut statement = connection.prepare("SELECT s.message_id,s.widget_id,s.spec_sha256,s.columns_json,s.rows_json,s.row_count,s.truncated,s.computed_at_ms FROM message_widget_snapshots s JOIN messages m ON m.id=s.message_id WHERE m.conversation_id=?1 ORDER BY s.computed_at_ms,s.message_id,s.widget_id")?;
            statement
                .query_map([&conversation_id], row_widget_snapshot)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(Into::into)
        })
        .await
    }

    pub async fn rename_conversation(&self, id: String, title: String) -> Result<bool, StoreError> {
        if title.trim().is_empty() || title.len() > 160 {
            return Err(StoreError("Title must be between 1 and 160 bytes.".into()));
        }
        self.call(move |connection| {
            Ok(connection.execute(
                "UPDATE conversations SET title=?2,title_is_manual=1,updated_at_ms=?3 WHERE id=?1",
                params![id, title.trim(), now_ms()],
            )? == 1)
        })
        .await
    }

    /// Patch conversation metadata. `instructions: Some(s)` applies after trim; empty clears the column.
    /// `None` for a field means leave it unchanged.
    #[allow(clippy::too_many_arguments)]
    pub async fn patch_conversation(
        &self,
        id: String,
        title: Option<String>,
        instructions: Option<String>,
        model_web_search: Option<bool>,
        memory_enabled: Option<bool>,
        model_ui: Option<bool>,
        model_plugins: Option<bool>,
    ) -> Result<Option<ConversationSummary>, StoreError> {
        if title
            .as_ref()
            .is_some_and(|t| t.trim().is_empty() || t.len() > 160)
        {
            return Err(StoreError("Title must be between 1 and 160 bytes.".into()));
        }
        if let Some(text) = &instructions {
            let trimmed = text.trim();
            if !trimmed.is_empty() && trimmed.len() > 8000 {
                return Err(StoreError(
                    "Instructions must be at most 8000 bytes after trimming.".into(),
                ));
            }
        }
        self.call(move |connection| {
            let exists: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM conversations WHERE id=?1)",
                [&id],
                |row| row.get(0),
            )?;
            if !exists {
                return Ok(None);
            }
            let now = now_ms();
            if let Some(title) = title {
                connection.execute(
                    "UPDATE conversations SET title=?2,title_is_manual=1,updated_at_ms=?3 WHERE id=?1",
                    params![id, title.trim(), now],
                )?;
            }
            if let Some(text) = instructions {
                let trimmed = text.trim();
                let value: Option<&str> = if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed)
                };
                connection.execute(
                    "UPDATE conversations SET instructions=?2,updated_at_ms=?3 WHERE id=?1",
                    params![id, value, now],
                )?;
            }
            if let Some(flag) = model_web_search {
                connection.execute(
                    "UPDATE conversations SET model_web_search=?2,updated_at_ms=?3 WHERE id=?1",
                    params![id, i64::from(flag), now],
                )?;
            }
            if let Some(flag) = memory_enabled {
                connection.execute(
                    "UPDATE conversations SET memory_enabled=?2,updated_at_ms=?3 WHERE id=?1",
                    params![id, i64::from(flag), now],
                )?;
            }
            if let Some(flag) = model_ui {
                connection.execute(
                    "UPDATE conversations SET model_ui=?2,updated_at_ms=?3 WHERE id=?1",
                    params![id, i64::from(flag), now],
                )?;
            }
            if let Some(flag) = model_plugins {
                connection.execute(
                    "UPDATE conversations SET model_plugins=?2,updated_at_ms=?3 WHERE id=?1",
                    params![id, i64::from(flag), now],
                )?;
            }
            let conversation = connection.query_row("SELECT id,title,created_at_ms,updated_at_ms,selected_branch_id,archived,pinned,(SELECT folder_id FROM conversation_folders WHERE conversation_id=conversations.id),(SELECT f.name FROM conversation_folders cf JOIN folders f ON f.id=cf.folder_id WHERE cf.conversation_id=conversations.id),instructions,model_web_search,memory_enabled,model_ui,model_plugins FROM conversations WHERE id=?1", [&id], row_conversation)?;
            Ok(Some(conversation))
        })
        .await
    }

    pub async fn select_branch(
        &self,
        conversation_id: String,
        branch_id: String,
    ) -> Result<bool, StoreError> {
        self.call(move |connection| {
            Ok(connection.execute("UPDATE conversations SET selected_branch_id=?2,updated_at_ms=?3 WHERE id=?1 AND EXISTS(SELECT 1 FROM branches WHERE id=?2 AND conversation_id=?1)", params![conversation_id,branch_id,now_ms()])? == 1)
        }).await
    }

    pub async fn edit_message(
        &self,
        conversation_id: String,
        message_id: String,
        content: String,
        tool: Option<String>,
    ) -> Result<BranchRecord, StoreError> {
        if content.trim().is_empty()
            || content.len() > 1024 * 1024
            || tool.as_deref().is_some_and(|tool| tool != "deepresearch")
        {
            return Err(StoreError(
                "Edited message must contain 1 to 1,048,576 bytes.".into(),
            ));
        }
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let (role,parent_id,source_branch): (String,Option<String>,String) = transaction.query_row("SELECT role,parent_id,branch_id FROM messages WHERE id=?1 AND conversation_id=?2", params![message_id,conversation_id], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?))).optional()?.ok_or_else(|| StoreError("Message was not found.".into()))?;
            if role != "user" { return Err(StoreError("Only user messages can be edited.".into())); }
            let count: i64 = transaction.query_row("SELECT count(*) FROM branches WHERE conversation_id=?1", [&conversation_id], |row| row.get(0))?;
            let now = now_ms();
            let branch_id = Uuid::new_v4().to_string();
            let name = format!("Edit {}", count);
            transaction.execute("INSERT INTO branches(id,conversation_id,name,tip_message_id,created_at_ms,parent_branch_id,fork_message_id) VALUES(?1,?2,?3,?4,?5,?6,?7)", params![branch_id,conversation_id,name,parent_id,now,source_branch,message_id])?;
            let new_message_id = Uuid::new_v4().to_string();
            let mut parts = vec![serde_json::json!({ "type":"text", "text": content })];
            if let Some(tool) = tool.as_deref() {
                parts.push(serde_json::json!({ "type":"tool", "name": tool }));
            }
            let content_json = serde_json::Value::Array(parts).to_string();
            transaction.execute("INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES(?1,?2,?3,?4,'user',?5,?6)", params![new_message_id,conversation_id,branch_id,parent_id,content_json,now])?;
            transaction.execute("UPDATE branches SET tip_message_id=?2 WHERE id=?1", params![branch_id,new_message_id])?;
            transaction.execute("UPDATE conversations SET selected_branch_id=?2,updated_at_ms=?3 WHERE id=?1", params![conversation_id,branch_id,now])?;
            transaction.commit()?;
            Ok(BranchRecord { id:branch_id,conversation_id,name,tip_message_id:Some(new_message_id),created_at_ms:now,parent_branch_id:Some(source_branch),fork_message_id:Some(message_id) })
        }).await
    }

    /// Copy the selected branch up to `message_id` into a fresh conversation.
    /// The new conversation starts on a single Main branch without run history,
    /// while preserving messages, attachments, conversation instructions, and
    /// web evidence needed to render existing citations.
    pub async fn branch_message_to_new_conversation(
        &self,
        message_id: String,
    ) -> Result<ConversationSummary, StoreError> {
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let (source_conversation_id, source_title, instructions, model_web_search, memory_enabled, model_ui, model_plugins): (
                String,
                String,
                Option<String>,
                i64,
                i64,
                i64,
                i64,
            ) = transaction
                .query_row(
                    "SELECT c.id,c.title,c.instructions,c.model_web_search,c.memory_enabled,c.model_ui,c.model_plugins FROM messages m JOIN conversations c ON c.id=m.conversation_id WHERE m.id=?1",
                    [&message_id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?, row.get(6)?)),
                )
                .optional()?
                .ok_or_else(|| StoreError("Message was not found.".into()))?;
            let chain = {
                let mut statement = transaction.prepare(
                    "WITH RECURSIVE chain(id,parent_id,role,content_json,created_at_ms,depth) AS (SELECT id,parent_id,role,content_json,created_at_ms,0 FROM messages WHERE id=?1 UNION ALL SELECT m.id,m.parent_id,m.role,m.content_json,m.created_at_ms,c.depth+1 FROM messages m JOIN chain c ON m.id=c.parent_id) SELECT id,parent_id,role,content_json,created_at_ms FROM chain ORDER BY depth DESC",
                )?;
                statement
                    .query_map([&message_id], |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, Option<String>>(1)?,
                            row.get::<_, String>(2)?,
                            row.get::<_, String>(3)?,
                            row.get::<_, i64>(4)?,
                        ))
                    })?
                    .collect::<Result<Vec<_>, _>>()?
            };
            if chain.is_empty() {
                return Err(StoreError("Message chain is empty.".into()));
            }
            let now = now_ms();
            let conversation_id = Uuid::new_v4().to_string();
            let branch_id = Uuid::new_v4().to_string();
            let title = format!("{source_title} (branch)")
                .chars()
                .take(160)
                .collect::<String>();
            transaction.execute(
                "INSERT INTO conversations(id,title,created_at_ms,updated_at_ms,selected_branch_id,archived,pinned,instructions,model_web_search,memory_enabled,model_ui,title_is_manual,model_plugins) VALUES(?1,?2,?3,?3,?4,0,0,?5,?6,?7,?8,1,?9)",
                params![
                    conversation_id,
                    title,
                    now,
                    branch_id,
                    instructions,
                    model_web_search,
                    memory_enabled,
                    model_ui,
                    model_plugins
                ],
            )?;
            transaction.execute(
                "INSERT INTO branches(id,conversation_id,name,tip_message_id,created_at_ms) VALUES(?1,?2,'Main',NULL,?3)",
                params![branch_id, conversation_id, now],
            )?;
            let mut new_tip = None;
            for (old_id, _parent_id, role, content_json, created_at_ms) in chain {
                let new_id = Uuid::new_v4().to_string();
                transaction.execute(
                    "INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                    params![
                        new_id,
                        conversation_id,
                        branch_id,
                        new_tip,
                        role,
                        content_json,
                        created_at_ms
                    ],
                )?;
                transaction.execute(
                    "INSERT INTO message_attachments(message_id,attachment_id) SELECT ?2,attachment_id FROM message_attachments WHERE message_id=?1",
                    params![old_id, new_id],
                )?;
                new_tip = Some(new_id);
            }
            transaction.execute(
                "UPDATE branches SET tip_message_id=?2 WHERE id=?1",
                params![branch_id, new_tip],
            )?;
            transaction.execute(
                "INSERT INTO web_evidence(id,conversation_id,title,url,snippet,trust,content_snapshot,snapshot_sha256,created_at_ms,fetched_at_ms) SELECT id,?2,title,url,snippet,trust,content_snapshot,snapshot_sha256,created_at_ms,fetched_at_ms FROM web_evidence WHERE conversation_id=?1",
                params![source_conversation_id, conversation_id],
            )?;
            transaction.commit()?;
            Ok(ConversationSummary {
                id: conversation_id,
                title,
                created_at_ms: now,
                updated_at_ms: now,
                selected_branch_id: branch_id,
                archived: false,
                pinned: false,
                folder_id: None,
                folder_name: None,
                instructions,
                model_web_search: model_web_search != 0,
                memory_enabled: memory_enabled != 0,
                model_ui: model_ui != 0,
                model_plugins: model_plugins != 0,
            })
        })
        .await
    }

    pub async fn regenerate_message(
        &self,
        message_id: String,
        model_connection_id: String,
        model_id: String,
    ) -> Result<RunRecord, StoreError> {
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let (conversation_id,source_branch,parent_id,role): (String,String,Option<String>,String) = transaction.query_row("SELECT conversation_id,branch_id,parent_id,role FROM messages WHERE id=?1", [&message_id], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?))).optional()?.ok_or_else(|| StoreError("Message was not found.".into()))?;
            if role != "assistant" { return Err(StoreError("Only assistant messages can be regenerated.".into())); }
            let prompt_id = parent_id.ok_or_else(|| StoreError("Assistant message has no prompt to regenerate.".into()))?;
            let active: bool = transaction.query_row("SELECT EXISTS(SELECT 1 FROM runs WHERE conversation_id=?1 AND status IN ('queued','streaming'))", [&conversation_id], |row| row.get(0))?;
            if active { return Err(StoreError("This conversation already has an active generation.".into())); }
            let active_count: i64 = transaction.query_row("SELECT count(*) FROM runs WHERE status IN ('queued','streaming')", [], |row| row.get(0))?;
            if active_count >= MAX_ACTIVE_RUNS { return Err(StoreError("EggUI has reached its active generation limit.".into())); }
            let count: i64 = transaction.query_row("SELECT count(*) FROM branches WHERE conversation_id=?1", [&conversation_id], |row| row.get(0))?;
            let now = now_ms();
            let branch_id = Uuid::new_v4().to_string();
            let name = format!("Regenerate {}", count);
            transaction.execute("INSERT INTO branches(id,conversation_id,name,tip_message_id,created_at_ms,parent_branch_id,fork_message_id) VALUES(?1,?2,?3,?4,?5,?6,?7)", params![branch_id,conversation_id,name,prompt_id,now,source_branch,message_id])?;
            let run_id = Uuid::new_v4().to_string();
            let (instructions_snapshot, project_instructions_snapshot) =
                instruction_snapshots(&transaction, &conversation_id)?;
            transaction.execute("INSERT INTO runs(id,conversation_id,branch_id,parent_message_id,model_connection_id,model_id,status,last_sequence,partial_text,partial_reasoning,checkpoint_sequence,instructions_snapshot,project_instructions_snapshot,created_at_ms,updated_at_ms) VALUES(?1,?2,?3,?4,?5,?6,'queued',0,'','',0,?7,?8,?9,?9)", params![run_id,conversation_id,branch_id,prompt_id,model_connection_id,model_id,instructions_snapshot,project_instructions_snapshot,now])?;
            transaction.execute("UPDATE conversations SET selected_branch_id=?2,updated_at_ms=?3 WHERE id=?1", params![conversation_id,branch_id,now])?;
            transaction.commit()?;
            Ok(RunRecord { id:run_id,conversation_id,branch_id,parent_message_id:Some(prompt_id),model_connection_id,model_id,status:RunStatus::Queued,last_sequence:0,partial_text:String::new(),partial_reasoning:String::new(),instructions_snapshot,project_instructions_snapshot,memory_snapshot:None,created_at_ms:now,updated_at_ms:now })
        }).await
    }

    pub async fn generate_for_user_message(
        &self,
        message_id: String,
        model_connection_id: String,
        model_id: String,
    ) -> Result<RunRecord, StoreError> {
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let (conversation_id,branch_id,role): (String,String,String) = transaction.query_row("SELECT conversation_id,branch_id,role FROM messages WHERE id=?1", [&message_id], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?))).optional()?.ok_or_else(|| StoreError("Message was not found.".into()))?;
            if role != "user" { return Err(StoreError("Generation must start from a user message.".into())); }
            let active: bool = transaction.query_row("SELECT EXISTS(SELECT 1 FROM runs WHERE conversation_id=?1 AND status IN ('queued','streaming'))", [&conversation_id], |row| row.get(0))?;
            if active { return Err(StoreError("This conversation already has an active generation.".into())); }
            let active_count: i64 = transaction.query_row("SELECT count(*) FROM runs WHERE status IN ('queued','streaming')", [], |row| row.get(0))?;
            if active_count >= MAX_ACTIVE_RUNS { return Err(StoreError("EggUI has reached its active generation limit.".into())); }
            let now = now_ms();
            let run_id = Uuid::new_v4().to_string();
            let (instructions_snapshot, project_instructions_snapshot) =
                instruction_snapshots(&transaction, &conversation_id)?;
            transaction.execute("INSERT INTO runs(id,conversation_id,branch_id,parent_message_id,model_connection_id,model_id,status,last_sequence,partial_text,partial_reasoning,checkpoint_sequence,instructions_snapshot,project_instructions_snapshot,created_at_ms,updated_at_ms) VALUES(?1,?2,?3,?4,?5,?6,'queued',0,'','',0,?7,?8,?9,?9)", params![run_id,conversation_id,branch_id,message_id,model_connection_id,model_id,instructions_snapshot,project_instructions_snapshot,now])?;
            transaction.commit()?;
            Ok(RunRecord { id:run_id,conversation_id,branch_id,parent_message_id:Some(message_id),model_connection_id,model_id,status:RunStatus::Queued,last_sequence:0,partial_text:String::new(),partial_reasoning:String::new(),instructions_snapshot,project_instructions_snapshot,memory_snapshot:None,created_at_ms:now,updated_at_ms:now })
        }).await
    }

    pub async fn delete_conversation(&self, id: String) -> Result<bool, StoreError> {
        self.delete_conversation_with_memory(id, false).await
    }

    /// Delete a conversation, retaining memory provenance by default. When
    /// `delete_derived_memories` is set, memory items learned from this chat are
    /// removed as well.
    pub async fn delete_conversation_with_memory(
        &self,
        id: String,
        delete_derived_memories: bool,
    ) -> Result<bool, StoreError> {
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let exists: bool = transaction.query_row(
                "SELECT EXISTS(SELECT 1 FROM conversations WHERE id=?1)",
                [&id],
                |row| row.get(0),
            )?;
            if !exists {
                transaction.commit()?;
                return Ok(false);
            }
            if delete_derived_memories {
                transaction.execute(
                    "DELETE FROM memories WHERE source_conversation_id=?1",
                    [&id],
                )?;
            } else {
                transaction.execute(
                    "UPDATE memories SET source_conversation_id=NULL,source_message_id=NULL,source_run_id=NULL WHERE source_conversation_id=?1",
                    [&id],
                )?;
            }
            transaction.execute("DELETE FROM conversations WHERE id=?1", [&id])?;
            transaction.commit()?;
            Ok(true)
        })
        .await
    }

    pub async fn attachment_is_referenced(&self, id: String) -> Result<bool, StoreError> {
        self.call(move |connection| {
            Ok(connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM message_attachments WHERE attachment_id=?1)",
                [id],
                |row| row.get(0),
            )?)
        })
        .await
    }

    pub async fn register_attachment(
        &self,
        id: String,
        name: String,
        media_type: String,
        byte_length: usize,
        sha256: String,
    ) -> Result<(), StoreError> {
        self.call(move |connection| {
            connection.execute("INSERT INTO attachments(id,name,media_type,byte_length,sha256,created_at_ms) VALUES(?1,?2,?3,?4,?5,?6)", params![id,name,media_type,byte_length as i64,sha256,now_ms()])?;
            Ok(())
        }).await
    }

    pub async fn unregister_attachment(&self, id: String) -> Result<bool, StoreError> {
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let referenced: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM message_attachments WHERE attachment_id=?1)",
                [&id],
                |row| row.get(0),
            )?;
            if referenced {
                return Err(StoreError(
                    "Attachment is still referenced by conversation history.".into(),
                ));
            }
            let removed = tx.execute("DELETE FROM attachments WHERE id=?1", [&id])? == 1;
            tx.commit()?;
            Ok(removed)
        })
        .await
    }

    pub async fn save_web_evidence(&self, items: Vec<WebEvidence>) -> Result<(), StoreError> {
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            for item in items {
                tx.execute("INSERT INTO web_evidence(id,conversation_id,title,url,snippet,trust,created_at_ms) VALUES(?1,?2,?3,?4,?5,'external_untrusted',?6) ON CONFLICT(conversation_id,id) DO UPDATE SET title=excluded.title,url=excluded.url,snippet=excluded.snippet", params![item.id,item.conversation_id,item.title,item.url,item.snippet,item.created_at_ms])?;
            }
            tx.commit()?;
            Ok(())
        }).await
    }

    pub async fn insert_run_evidence(
        &self,
        run_id: String,
        conversation_id: String,
        evidence_id: String,
    ) -> Result<(), StoreError> {
        self.call(move |connection| {
            connection.execute(
                "INSERT OR IGNORE INTO run_evidence(run_id,conversation_id,evidence_id) VALUES(?1,?2,?3)",
                params![run_id, conversation_id, evidence_id],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn list_web_evidence(
        &self,
        conversation_id: String,
    ) -> Result<Vec<WebEvidence>, StoreError> {
        self.call(move |connection| {
            let mut statement = connection.prepare("SELECT id,conversation_id,title,url,snippet,trust,content_snapshot,snapshot_sha256,created_at_ms,fetched_at_ms FROM web_evidence WHERE conversation_id=?1 ORDER BY created_at_ms,id")?;
            let rows = statement.query_map([conversation_id], |row| Ok(WebEvidence { id:row.get(0)?,conversation_id:row.get(1)?,title:row.get(2)?,url:row.get(3)?,snippet:row.get(4)?,trust:row.get(5)?,content_snapshot:row.get(6)?,snapshot_sha256:row.get(7)?,created_at_ms:row.get(8)?,fetched_at_ms:row.get(9)? }))?;
            Ok(rows.collect::<Result<Vec<_>,_>>()?)
        }).await
    }

    pub async fn fetch_web_evidence(
        &self,
        conversation_id: String,
        id: String,
        content: String,
        sha256: String,
        fetched_at_ms: i64,
    ) -> Result<bool, StoreError> {
        self.call(move |connection| Ok(connection.execute("UPDATE web_evidence SET content_snapshot=?3,snapshot_sha256=?4,fetched_at_ms=?5 WHERE conversation_id=?1 AND id=?2", params![conversation_id,id,content,sha256,fetched_at_ms])? == 1)).await
    }

    pub async fn run_output_text(&self, run_id: String) -> Result<String, StoreError> {
        self.call(move |connection| {
            let (text, _) = content_since_checkpoint(connection, &run_id)?;
            Ok(text)
        })
        .await
    }

    pub async fn run_web_evidence(&self, run_id: String) -> Result<Vec<WebEvidence>, StoreError> {
        self.call(move |connection| {
            let mut statement = connection.prepare("SELECT e.id,e.conversation_id,e.title,e.url,e.snippet,e.trust,e.content_snapshot,e.snapshot_sha256,e.created_at_ms,e.fetched_at_ms FROM web_evidence e JOIN run_evidence r ON r.conversation_id=e.conversation_id AND r.evidence_id=e.id WHERE r.run_id=?1 ORDER BY e.created_at_ms,e.id")?;
            let rows = statement.query_map([run_id], |row| Ok(WebEvidence { id:row.get(0)?,conversation_id:row.get(1)?,title:row.get(2)?,url:row.get(3)?,snippet:row.get(4)?,trust:row.get(5)?,content_snapshot:row.get(6)?,snapshot_sha256:row.get(7)?,created_at_ms:row.get(8)?,fetched_at_ms:row.get(9)? }))?;
            Ok(rows.collect::<Result<Vec<_>,_>>()?)
        }).await
    }

    pub async fn insert_research_bundle(
        &self,
        run_id: String,
        conversation_id: String,
        mut bundle: ResearchBundle,
    ) -> Result<(), StoreError> {
        if run_id.trim().is_empty()
            || run_id.len() > MAX_RESEARCH_BUNDLE_ID_BYTES
            || conversation_id.trim().is_empty()
            || conversation_id.len() > MAX_RESEARCH_BUNDLE_ID_BYTES
        {
            return Err(StoreError("Invalid research bundle ownership.".into()));
        }
        bundle.validate();
        if bundle.id.is_empty()
            || bundle.id.len() > MAX_RESEARCH_BUNDLE_ID_BYTES
            || bundle.question.is_empty()
            || bundle.question.len() > MAX_RESEARCH_BUNDLE_QUESTION_BYTES
            || !matches!(bundle.tier.as_str(), "standard" | "thorough")
        {
            return Err(StoreError("Invalid research bundle.".into()));
        }
        let encoded = serde_json::to_string(&bundle)
            .map_err(|_| StoreError("Cannot encode research bundle.".into()))?;
        if encoded.len() > MAX_RESEARCH_BUNDLE_JSON_BYTES {
            return Err(StoreError(
                "Research bundle exceeded its size limit.".into(),
            ));
        }
        let id = bundle.id;
        let question = bundle.question;
        let aspect = bundle.aspect;
        let tier = bundle.tier;
        self.call(move |connection| {
            connection.execute(
                "INSERT INTO research_bundles(id,run_id,conversation_id,question,aspect,tier,bundle_json,created_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
                params![
                    id,
                    run_id,
                    conversation_id,
                    question,
                    aspect,
                    tier,
                    encoded,
                    now_ms()
                ],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn list_research_bundles_for_run(
        &self,
        run_id: String,
    ) -> Result<Vec<ResearchBundle>, StoreError> {
        if run_id.trim().is_empty() || run_id.len() > MAX_RESEARCH_BUNDLE_ID_BYTES {
            return Err(StoreError("Invalid generation run identifier.".into()));
        }
        self.call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT bundle_json FROM research_bundles WHERE run_id=?1 ORDER BY created_at_ms,id",
            )?;
            let rows = statement.query_map([run_id], |row| row.get::<_, String>(0))?;
            let mut bundles = Vec::new();
            for row in rows {
                bundles.push(parse_research_bundle(&row?)?);
            }
            Ok(bundles)
        })
        .await
    }

    pub async fn get_research_bundle(
        &self,
        id: String,
    ) -> Result<Option<ResearchBundle>, StoreError> {
        if id.trim().is_empty() || id.len() > MAX_RESEARCH_BUNDLE_ID_BYTES {
            return Err(StoreError("Invalid research bundle identifier.".into()));
        }
        self.call(move |connection| {
            let encoded: Option<String> = connection
                .query_row(
                    "SELECT bundle_json FROM research_bundles WHERE id=?1",
                    [&id],
                    |row| row.get(0),
                )
                .optional()?;
            encoded.as_deref().map(parse_research_bundle).transpose()
        })
        .await
    }

    /// Deletes one derived bundle row. Returns `true` when a row was removed.
    /// The portable message part is unaffected.
    pub async fn delete_research_bundle(&self, id: String) -> Result<bool, StoreError> {
        if id.trim().is_empty() || id.len() > MAX_RESEARCH_BUNDLE_ID_BYTES {
            return Err(StoreError("Invalid research bundle identifier.".into()));
        }
        self.call(move |connection| {
            let deleted = connection.execute("DELETE FROM research_bundles WHERE id=?1", [&id])?;
            Ok(deleted > 0)
        })
        .await
    }

    /// Most recent bundles for one conversation, bounded to 1–100 rows.
    pub async fn list_research_bundles_for_conversation(
        &self,
        conversation_id: String,
        limit: usize,
    ) -> Result<Vec<ResearchBundle>, StoreError> {
        if conversation_id.trim().is_empty() || conversation_id.len() > MAX_RESEARCH_BUNDLE_ID_BYTES
        {
            return Err(StoreError("Invalid conversation identifier.".into()));
        }
        let limit = limit.clamp(1, 100) as i64;
        self.call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT bundle_json FROM research_bundles WHERE conversation_id=?1 ORDER BY created_at_ms DESC,id DESC LIMIT ?2",
            )?;
            let rows = statement.query_map(params![conversation_id, limit], |row| {
                row.get::<_, String>(0)
            })?;
            let mut bundles = Vec::new();
            for row in rows {
                bundles.push(parse_research_bundle(&row?)?);
            }
            Ok(bundles)
        })
        .await
    }

    pub async fn attachment_ids(&self) -> Result<HashSet<String>, StoreError> {
        self.call(move |connection| {
            let mut statement = connection.prepare("SELECT id FROM attachments")?;
            let ids = statement
                .query_map([], |row| row.get(0))?
                .collect::<Result<HashSet<String>, _>>()?;
            Ok(ids)
        })
        .await
    }

    pub async fn begin_run(&self, request: BeginRun) -> Result<StartedRun, StoreError> {
        if request.user_content.len() > 1024 * 1024
            || request
                .tool
                .as_deref()
                .is_some_and(|tool| tool != "deepresearch")
            || request.attachments.len() > 8
            || request.evidence_ids.len() > 5
            || request.model_id.trim().is_empty()
            || request.model_id.len() > 512
            || request.model_connection_id.len() > 128
        {
            return Err(StoreError(
                "Message or model selection exceeds its configured limit.".into(),
            ));
        }
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let branch_id: String = transaction.query_row("SELECT selected_branch_id FROM conversations WHERE id=?1", [&request.conversation_id], |row| row.get(0))?;
            let active: bool = transaction.query_row("SELECT EXISTS(SELECT 1 FROM runs WHERE conversation_id=?1 AND status IN ('queued','streaming'))", [&request.conversation_id], |row| row.get(0))?;
            if active { return Err(StoreError("This conversation already has an active generation.".into())); }
            let active_count: i64 = transaction.query_row("SELECT count(*) FROM runs WHERE status IN ('queued','streaming')", [], |row| row.get(0))?;
            if active_count >= MAX_ACTIVE_RUNS { return Err(StoreError("EggUI has reached its active generation limit.".into())); }
            let parent_message_id: Option<String> = transaction.query_row("SELECT tip_message_id FROM branches WHERE id=?1", [&branch_id], |row| row.get(0))?;
            let now = now_ms();
            let message_id = Uuid::new_v4().to_string();
            let title_candidate = first_text(&request.user_content);
            let mut parts = vec![serde_json::json!({ "type":"text", "text": request.user_content })];
            if let Some(tool) = request.tool.as_deref() {
                parts.push(serde_json::json!({ "type":"tool", "name": tool }));
            }
            parts.extend(request.attachments.iter().cloned());
            let content_json = serde_json::Value::Array(parts).to_string();
            transaction.execute("INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES(?1,?2,?3,?4,'user',?5,?6)", params![message_id, request.conversation_id, branch_id, parent_message_id, content_json, now])?;
            for part in &request.attachments {
                let attachment_id = part.get("attachment_id").and_then(serde_json::Value::as_str).ok_or_else(|| StoreError("Invalid attachment reference.".into()))?;
                transaction.execute("INSERT INTO message_attachments(message_id,attachment_id) VALUES(?1,?2)", params![message_id, attachment_id])?;
            }
            transaction.execute("UPDATE branches SET tip_message_id=?2 WHERE id=?1", params![branch_id, message_id])?;
            if !title_candidate.is_empty() {
                transaction.execute("UPDATE conversations SET title=substr(?2,1,80) WHERE id=?1 AND title='New conversation' AND title_is_manual=0", params![request.conversation_id, title_candidate])?;
            }
            let run_id = Uuid::new_v4().to_string();
            let (instructions_snapshot, project_instructions_snapshot) =
                instruction_snapshots(&transaction, &request.conversation_id)?;
            transaction.execute("INSERT INTO runs(id,conversation_id,branch_id,parent_message_id,model_connection_id,model_id,status,last_sequence,partial_text,partial_reasoning,checkpoint_sequence,instructions_snapshot,project_instructions_snapshot,created_at_ms,updated_at_ms) VALUES(?1,?2,?3,?4,?5,?6,'queued',0,'','',0,?7,?8,?9,?9)", params![run_id, request.conversation_id, branch_id, message_id, request.model_connection_id, request.model_id,instructions_snapshot,project_instructions_snapshot,now])?;
            for evidence_id in &request.evidence_ids {
                transaction.execute("INSERT INTO run_evidence(run_id,conversation_id,evidence_id) VALUES(?1,?2,?3)", params![run_id,request.conversation_id,evidence_id])?;
            }
            transaction.execute("UPDATE conversations SET updated_at_ms=?2 WHERE id=?1", params![request.conversation_id, now])?;
            transaction.commit()?;
            let user_message = MessageRecord { id: message_id, conversation_id: request.conversation_id.clone(), branch_id: branch_id.clone(), parent_id: parent_message_id, role: "user".into(), content_json, created_at_ms: now };
            let run = RunRecord { id: run_id, conversation_id: request.conversation_id, branch_id, parent_message_id: Some(user_message.id.clone()), model_connection_id: request.model_connection_id, model_id: request.model_id, status: RunStatus::Queued, last_sequence: 0, partial_text: String::new(), partial_reasoning: String::new(), instructions_snapshot, project_instructions_snapshot, memory_snapshot: None, created_at_ms: now, updated_at_ms: now };
            Ok(StartedRun { user_message, run })
        }).await
    }

    pub async fn append_event(&self, event: GenerationEvent) -> Result<AppendResult, StoreError> {
        if event.version != GENERATION_EVENT_VERSION || event.sequence == 0 {
            return Err(StoreError(
                "Unsupported or invalid generation event.".into(),
            ));
        }
        self.call(move |connection| append_event_tx(connection, event))
            .await
    }

    /// Atomically stop an active run and append its terminal cancellation event.
    /// Repeated cancellation requests return the already terminal run unchanged.
    pub async fn cancel_run(&self, id: String) -> Result<RunRecord, StoreError> {
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let state: Option<(String, i64)> = transaction
                .query_row("SELECT status,last_sequence FROM runs WHERE id=?1", [&id], |row| Ok((row.get(0)?, row.get(1)?)))
                .optional()?;
            let Some((status, sequence)) = state else {
                return Err(StoreError("Generation run was not found.".into()));
            };
            if status == "queued" || status == "streaming" {
                let event = GenerationEvent {
                    version: GENERATION_EVENT_VERSION,
                    run_id: id.clone(),
                    sequence: (sequence as u64).saturating_add(1),
                    event: GenerationEventKind::Cancelled,
                };
                insert_event(&transaction, &event, true)?;
                let (partial_text, partial_reasoning) = content_since_checkpoint(&transaction, &id)?;
                transaction.execute(
                    "UPDATE runs SET status='cancelled',last_sequence=?2,partial_text=?3,partial_reasoning=?4,checkpoint_sequence=?2,updated_at_ms=?5 WHERE id=?1",
                    params![id, event.sequence as i64, partial_text, partial_reasoning, now_ms()],
                )?;
            }
            let run = load_run_tx(&transaction, &id)?
                .ok_or_else(|| StoreError("Generation run was not found.".into()))?;
            transaction.commit()?;
            Ok(run)
        }).await
    }

    pub async fn get_run(&self, id: String) -> Result<Option<RunRecord>, StoreError> {
        self.call(move |connection| load_run(connection, &id)).await
    }

    pub async fn active_conversation_ids(&self) -> Result<HashSet<String>, StoreError> {
        self.call(|connection| {
            let mut statement = connection.prepare(
                "SELECT DISTINCT conversation_id FROM runs WHERE status IN ('queued','streaming')",
            )?;
            let ids = statement
                .query_map([], |row| row.get(0))?
                .collect::<Result<HashSet<String>, _>>()?;
            Ok(ids)
        })
        .await
    }

    pub async fn latest_run_for_conversation(
        &self,
        conversation_id: String,
    ) -> Result<Option<RunRecord>, StoreError> {
        self.call(move |connection| {
            let id: Option<String> = connection
                .query_row(
                    "SELECT id FROM runs WHERE conversation_id=?1 AND branch_id=(SELECT selected_branch_id FROM conversations WHERE id=?1) ORDER BY created_at_ms DESC,id DESC LIMIT 1",
                    [&conversation_id],
                    |row| row.get(0),
                )
                .optional()?;
            match id { Some(id) => load_run(connection, &id), None => Ok(None) }
        })
        .await
    }

    pub async fn retry_run(&self, failed_run_id: String) -> Result<RunRecord, StoreError> {
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let prior: Option<(String,String,Option<String>,String,String,String)> = transaction.query_row(
                "SELECT conversation_id,branch_id,parent_message_id,model_connection_id,model_id,status FROM runs WHERE id=?1",
                [&failed_run_id],
                |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?,row.get(4)?,row.get(5)?)),
            ).optional()?;
            let Some((conversation_id,branch_id,parent_message_id,connection_id,model_id,status)) = prior else {
                return Err(StoreError("Generation run was not found.".into()));
            };
            if status != "failed" || parent_message_id.is_none() {
                return Err(StoreError("Only a failed run with a user message can be retried.".into()));
            }
            let active: bool = transaction.query_row("SELECT EXISTS(SELECT 1 FROM runs WHERE conversation_id=?1 AND status IN ('queued','streaming'))", [&conversation_id], |row| row.get(0))?;
            if active { return Err(StoreError("This conversation already has an active generation.".into())); }
            let active_count: i64 = transaction.query_row("SELECT count(*) FROM runs WHERE status IN ('queued','streaming')", [], |row| row.get(0))?;
            if active_count >= MAX_ACTIVE_RUNS { return Err(StoreError("EggUI has reached its active generation limit.".into())); }
            let now = now_ms();
            let run_id = Uuid::new_v4().to_string();
            let (instructions_snapshot, project_instructions_snapshot): (
                Option<String>,
                Option<String>,
            ) = transaction
                .query_row(
                    "SELECT instructions_snapshot,project_instructions_snapshot FROM runs WHERE id=?1",
                    [&failed_run_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?
                .unwrap_or((None, None));
            transaction.execute("INSERT INTO runs(id,conversation_id,branch_id,parent_message_id,model_connection_id,model_id,status,last_sequence,partial_text,partial_reasoning,checkpoint_sequence,instructions_snapshot,project_instructions_snapshot,created_at_ms,updated_at_ms) VALUES(?1,?2,?3,?4,?5,?6,'queued',0,'','',0,?7,?8,?9,?9)", params![run_id,conversation_id,branch_id,parent_message_id,connection_id,model_id,instructions_snapshot,project_instructions_snapshot,now])?;
            transaction.execute("UPDATE conversations SET updated_at_ms=?2 WHERE id=?1", params![conversation_id,now])?;
            transaction.commit()?;
            Ok(RunRecord { id:run_id,conversation_id,branch_id,parent_message_id,model_connection_id:connection_id,model_id,status:RunStatus::Queued,last_sequence:0,partial_text:String::new(),partial_reasoning:String::new(),instructions_snapshot,project_instructions_snapshot,memory_snapshot:None,created_at_ms:now,updated_at_ms:now })
        }).await
    }

    pub async fn events_after(
        &self,
        id: String,
        after: u64,
        limit: usize,
    ) -> Result<Vec<GenerationEvent>, StoreError> {
        let after = after.min(i64::MAX as u64) as i64;
        let limit = limit.clamp(1, MAX_EVENT_REPLAY) as i64;
        self.call(move |connection| {
            let mut statement = connection.prepare("SELECT event_json FROM run_events WHERE run_id=?1 AND sequence>?2 ORDER BY sequence LIMIT ?3")?;
            let rows = statement.query_map(params![id, after, limit], |row| row.get::<_, String>(0))?;
            rows.map(|row| serde_json::from_str(&row?).map_err(|_| rusqlite::Error::InvalidQuery)).collect::<Result<Vec<_>, _>>().map_err(Into::into)
        }).await
    }

    pub async fn recover_incomplete_runs(&self) -> Result<(), StoreError> {
        self.call(|connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let mut statement = transaction.prepare("SELECT id,last_sequence FROM runs WHERE status IN ('queued','streaming')")?;
            let stale = statement.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)))?.collect::<Result<Vec<_>, _>>()?;
            drop(statement);
            for (id, sequence) in stale {
                let next = sequence + 1;
                let event = GenerationEvent { version: GENERATION_EVENT_VERSION, run_id: id.clone(), sequence: next as u64, event: GenerationEventKind::Interrupted };
                insert_event(&transaction, &event, true)?;
                let (partial_text, partial_reasoning) = content_since_checkpoint(&transaction, &id)?;
                transaction.execute("UPDATE runs SET status='interrupted',last_sequence=?2,partial_text=?3,partial_reasoning=?4,checkpoint_sequence=?2,updated_at_ms=?5 WHERE id=?1", params![id, next, partial_text, partial_reasoning, now_ms()])?;
            }
            transaction.commit()?;
            Ok(())
        }).await
    }

    async fn call<T, F>(&self, operation: F) -> Result<T, StoreError>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> Result<T, StoreError> + Send + 'static,
    {
        let path = self.path.clone();
        task::spawn_blocking(move || {
            let mut connection = open_connection(&path)?;
            operation(&mut connection)
        })
        .await
        .map_err(|_| StoreError("Store worker task failed.".into()))?
    }
}

fn initialize(path: &Path) -> Result<(), StoreError> {
    let mut connection = open_connection(path)?;
    connection.pragma_update(None, "journal_mode", "WAL")?;
    connection.pragma_update(None, "synchronous", "FULL")?;
    let version: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version > SCHEMA_VERSION {
        return Err(StoreError(
            "Conversation database is newer than this EggUI version.".into(),
        ));
    }
    if version < SCHEMA_VERSION {
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut migrated = version;
        if migrated == 0 {
            transaction.execute_batch(include_str!("../migrations/0001_initial.sql"))?;
            migrated = 1;
        }
        if migrated == 1 {
            transaction.execute_batch(include_str!("../migrations/0002_message_branches.sql"))?;
            migrated = 2;
        }
        if migrated == 2 {
            transaction.execute_batch(include_str!(
                "../migrations/0003_search_organization_drafts.sql"
            ))?;
            migrated = 3;
        }
        if migrated == 3 {
            transaction.execute_batch(include_str!("../migrations/0004_attachments.sql"))?;
            migrated = 4;
        }
        if migrated == 4 {
            transaction.execute_batch(include_str!("../migrations/0005_web_evidence.sql"))?;
            migrated = 5;
        }
        if migrated == 5 {
            transaction.execute_batch(include_str!(
                "../migrations/0006_conversation_instructions.sql"
            ))?;
            migrated = 6;
        }
        if migrated == 6 {
            transaction.execute_batch(include_str!(
                "../migrations/0007_run_instructions_snapshot.sql"
            ))?;
            migrated = 7;
        }
        if migrated == 7 {
            transaction
                .execute_batch(include_str!("../migrations/0008_web_search_defaults.sql"))?;
            migrated = 8;
        }
        if migrated == 8 {
            transaction.execute_batch(include_str!("../migrations/0009_scoped_memory.sql"))?;
            migrated = 9;
        }
        if migrated == 9 {
            transaction.execute_batch(include_str!("../migrations/0010_memory_extraction.sql"))?;
            migrated = 10;
        }
        if migrated == 10 {
            transaction.execute_batch(include_str!("../migrations/0011_research_bundles.sql"))?;
            migrated = 11;
        }
        if migrated == 11 {
            transaction
                .execute_batch(include_str!("../migrations/0012_conversation_model_ui.sql"))?;
            migrated = 12;
        }
        if migrated == 12 {
            transaction.execute_batch(include_str!("../migrations/0013_widget_snapshots.sql"))?;
            migrated = 13;
        }
        if migrated == 13 {
            transaction.execute_batch(include_str!(
                "../migrations/0014_conversation_model_plugins.sql"
            ))?;
            migrated = 14;
        }
        if migrated == 14 {
            transaction.execute_batch(include_str!(
                "../migrations/0015_project_identity_and_instructions.sql"
            ))?;
            migrated = 15;
        }
        if migrated != SCHEMA_VERSION {
            return Err(StoreError(
                "No migration path exists for this database schema.".into(),
            ));
        }
        transaction.commit()?;
    }
    Ok(())
}

/// Recognizes any fenced-code opening line and returns its marker, fence
/// length, and info string. A widget fence is a code fence whose first info
/// token is `chart` or `ui`.
fn code_fence_open(line: &str) -> Option<(char, usize, &str)> {
    let line = line.trim_end_matches(['\r', '\n']);
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let rest = &line[indent..];
    let marker = rest.chars().next()?;
    if marker != '`' && marker != '~' {
        return None;
    }
    let ticks = rest
        .chars()
        .take_while(|character| *character == marker)
        .count();
    if ticks < 3 {
        return None;
    }
    let info = rest[ticks..].trim();
    if marker == '`' && info.contains('`') {
        return None;
    }
    Some((marker, ticks, info))
}

fn code_fence_close(line: &str, marker: char, opening_ticks: usize) -> bool {
    let line = line.trim_end_matches(['\r', '\n']);
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return false;
    }
    let rest = &line[indent..];
    let ticks = rest
        .chars()
        .take_while(|character| *character == marker)
        .count();
    ticks >= opening_ticks && rest[ticks..].trim().is_empty()
}

/// Replaces a chart fence with a bounded one-line summary that carries the
/// visible title but none of the JSON keys or values. Anything that cannot be
/// read as a chart object becomes an omission marker.
fn chart_index_summary(body: &str) -> String {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body.trim()) else {
        return "[chart omitted]".into();
    };
    let Some(object) = value.as_object() else {
        return "[chart omitted]".into();
    };
    let Some(title) = object
        .get("title")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|title| !title.is_empty())
    else {
        return "[chart omitted]".into();
    };
    let chart_type: String = object
        .get("type")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("chart")
        .chars()
        .take(40)
        .collect();
    let points = object
        .get("data")
        .and_then(|data| data.get("values"))
        .and_then(serde_json::Value::as_array)
        .map_or(0, Vec::len);
    let title: String = title
        .chars()
        .take(120)
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect();
    format!(
        "[chart: {chart_type}, \"{}\", {points} points]",
        title.trim()
    )
}

/// Strips widget fences from text before it enters the full-text index. Chart
/// fences collapse to their visible title summary; future `ui` fences are
/// removed entirely. The stored message content is never modified.
fn strip_widget_fences(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut lines = text.split_inclusive('\n');
    while let Some(line) = lines.next() {
        let Some((marker, ticks, info)) = code_fence_open(line) else {
            output.push_str(line);
            continue;
        };
        let language = info
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !matches!(language.as_str(), "chart" | "ui") {
            // An ordinary code fence may contain a line that looks like a
            // widget fence; copy the whole block unchanged.
            output.push_str(line);
            for inner in lines.by_ref() {
                output.push_str(inner);
                if code_fence_close(inner, marker, ticks) {
                    break;
                }
            }
            continue;
        }
        let mut body = String::new();
        let mut closed = false;
        for inner in lines.by_ref() {
            if code_fence_close(inner, marker, ticks) {
                closed = true;
                break;
            }
            body.push_str(inner);
        }
        output.push('\n');
        if closed && language == "chart" {
            output.push_str(&chart_index_summary(&body));
        } else if !closed && language == "chart" {
            output.push_str("[chart omitted]");
        }
        output.push('\n');
    }
    output
}

fn open_connection(path: &Path) -> Result<Connection, StoreError> {
    let connection = Connection::open(path)?;
    connection.busy_timeout(std::time::Duration::from_secs(5))?;
    connection.pragma_update(None, "foreign_keys", "ON")?;
    connection.pragma_update(None, "secure_delete", "ON")?;
    // Widget fences carry JSON that must never become search terms. The
    // migration and insert triggers call this deterministic function, so it
    // has to exist on every connection that can write messages.
    connection.create_scalar_function(
        "strip_widget_fences",
        1,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |context| {
            let text = context.get::<Option<String>>(0)?;
            Ok(text.map(|text| strip_widget_fences(&text)))
        },
    )?;
    Ok(connection)
}

fn max_event_bytes(event: &GenerationEventKind) -> usize {
    match event {
        GenerationEventKind::WidgetReady { .. } => MAX_WIDGET_EVENT_BYTES,
        _ => MAX_EVENT_BYTES,
    }
}

fn append_event_tx(
    connection: &mut Connection,
    event: GenerationEvent,
) -> Result<AppendResult, StoreError> {
    if event.run_id.is_empty() || event.run_id.len() > 128 {
        return Err(StoreError("Invalid run identifier.".into()));
    }
    let encoded = serde_json::to_string(&event)
        .map_err(|_| StoreError("Cannot encode generation event.".into()))?;
    if encoded.len() > max_event_bytes(&event.event) {
        return Err(StoreError(
            "Generation event exceeded its size limit.".into(),
        ));
    }
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let state: Option<(String, i64)> = transaction
        .query_row(
            "SELECT status,last_sequence FROM runs WHERE id=?1",
            [&event.run_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((status, last_sequence)) = state else {
        return Err(StoreError("Generation run was not found.".into()));
    };
    if event.sequence <= last_sequence as u64 {
        let stored: Option<String> = transaction
            .query_row(
                "SELECT event_json FROM run_events WHERE run_id=?1 AND sequence=?2",
                params![event.run_id, event.sequence as i64],
                |row| row.get(0),
            )
            .optional()?;
        if stored.as_deref()
            == Some(
                serde_json::to_string(&event)
                    .map_err(|_| StoreError("Cannot encode generation event.".into()))?
                    .as_str(),
            )
        {
            let run = load_run_tx(&transaction, &event.run_id)?
                .ok_or_else(|| StoreError("Generation run was not found.".into()))?;
            return Ok(AppendResult {
                inserted: false,
                run,
            });
        }
        return Err(StoreError(
            "Generation event sequence was already used.".into(),
        ));
    }
    if event.sequence != (last_sequence as u64).saturating_add(1) {
        return Err(StoreError(
            "Generation event sequence is not contiguous.".into(),
        ));
    }
    if matches!(
        status.as_str(),
        "completed" | "cancelled" | "failed" | "interrupted"
    ) {
        return Err(StoreError("Generation run is already terminal.".into()));
    }
    let terminal = is_terminal_event(&event.event);
    insert_event(&transaction, &event, terminal)?;

    let next_status = match event.event {
        GenerationEventKind::Completed { .. } => RunStatus::Completed,
        GenerationEventKind::Cancelled => RunStatus::Cancelled,
        GenerationEventKind::Failed { .. } => RunStatus::Failed,
        GenerationEventKind::Interrupted => RunStatus::Interrupted,
        _ => RunStatus::Streaming,
    };
    // Validate output from the last bounded checkpoint plus this small journal
    // window. The event log remains the source for replay.
    let (full_text, full_reasoning) = match content_since_checkpoint(&transaction, &event.run_id) {
        Ok(content) => content,
        Err(error) if error.0 == "Generation output exceeded the configured limit." => {
            transaction.execute(
                "DELETE FROM run_events WHERE run_id=?1 AND sequence=?2",
                params![event.run_id, event.sequence as i64],
            )?;
            let failure = GenerationEvent {
                version: GENERATION_EVENT_VERSION,
                run_id: event.run_id.clone(),
                sequence: event.sequence,
                event: GenerationEventKind::Failed {
                    code: "generation_output_too_large".into(),
                    message: "The generated response exceeded EggUI's output limit.".into(),
                },
            };
            insert_event(&transaction, &failure, true)?;
            let (partial_text, partial_reasoning) =
                content_since_checkpoint(&transaction, &event.run_id)?;
            transaction.execute("UPDATE runs SET status='failed',last_sequence=?2,partial_text=?3,partial_reasoning=?4,checkpoint_sequence=?2,updated_at_ms=?5 WHERE id=?1", params![event.run_id, event.sequence as i64, partial_text, partial_reasoning, now_ms()])?;
            transaction.commit()?;
            let run = load_run(connection, &event.run_id)?
                .ok_or_else(|| StoreError("Generation run was not found.".into()))?;
            return Ok(AppendResult {
                inserted: true,
                run,
            });
        }
        Err(error) => return Err(error),
    };
    let checkpoint = terminal
        || should_checkpoint(
            &transaction,
            &event,
            full_text.len().saturating_add(full_reasoning.len()),
        )?;
    let (checkpoint_text, checkpoint_reasoning) = if checkpoint {
        (full_text.clone(), full_reasoning.clone())
    } else {
        (String::new(), String::new())
    };

    let (final_text, research_paper, gaps) = match &event.event {
        GenerationEventKind::Completed {
            final_text,
            research_paper,
            gaps,
            ..
        } => (
            final_text.as_deref().filter(|text| !text.trim().is_empty()),
            research_paper.as_ref(),
            gaps.as_slice(),
        ),
        _ => (None, None, &[][..]),
    };
    let committed_text = final_text.unwrap_or(&checkpoint_text);

    if terminal {
        match &event.event {
            GenerationEventKind::Completed { .. } => {
                commit_assistant_message(
                    &transaction,
                    &event.run_id,
                    committed_text,
                    research_paper,
                    &checkpoint_reasoning,
                    gaps,
                    None,
                )?;
            }
            GenerationEventKind::Failed { code, message }
                if !committed_text.trim().is_empty()
                    || code == "finalization_failed"
                    || code == "search_provider_failed" =>
            {
                commit_assistant_message(
                    &transaction,
                    &event.run_id,
                    committed_text,
                    None,
                    &checkpoint_reasoning,
                    &[],
                    Some((code, message)),
                )?;
            }
            _ => {}
        }
        transaction.execute("UPDATE runs SET status=?2,last_sequence=?3,partial_text=?4,partial_reasoning=?5,checkpoint_sequence=?3,updated_at_ms=?6 WHERE id=?1", params![event.run_id, next_status.as_str(), event.sequence as i64, committed_text, checkpoint_reasoning, now_ms()])?;
    } else if checkpoint {
        transaction.execute("UPDATE runs SET status=?2,last_sequence=?3,partial_text=?4,partial_reasoning=?5,checkpoint_sequence=?3,updated_at_ms=?6 WHERE id=?1", params![event.run_id, next_status.as_str(), event.sequence as i64, checkpoint_text, checkpoint_reasoning, now_ms()])?;
    } else {
        transaction.execute(
            "UPDATE runs SET status=?2,last_sequence=?3,updated_at_ms=?4 WHERE id=?1",
            params![
                event.run_id,
                next_status.as_str(),
                event.sequence as i64,
                now_ms()
            ],
        )?;
    }
    transaction.commit()?;
    let run = load_run(connection, &event.run_id)?
        .ok_or_else(|| StoreError("Generation run was not found.".into()))?;
    Ok(AppendResult {
        inserted: true,
        run,
    })
}

fn is_terminal_event(event: &GenerationEventKind) -> bool {
    matches!(
        event,
        GenerationEventKind::Completed { .. }
            | GenerationEventKind::Cancelled
            | GenerationEventKind::Failed { .. }
            | GenerationEventKind::Interrupted
    )
}

fn insert_event(
    transaction: &rusqlite::Transaction<'_>,
    event: &GenerationEvent,
    terminal: bool,
) -> Result<(), StoreError> {
    let json = serde_json::to_string(event)
        .map_err(|_| StoreError("Cannot encode generation event.".into()))?;
    if json.len() > max_event_bytes(&event.event) {
        return Err(StoreError(
            "Generation event exceeded its size limit.".into(),
        ));
    }
    transaction.execute("INSERT INTO run_events(run_id,sequence,version,event_json,terminal,created_at_ms) VALUES(?1,?2,?3,?4,?5,?6)", params![event.run_id, event.sequence as i64, event.version, json, i64::from(terminal), now_ms()])?;
    Ok(())
}

fn should_checkpoint(
    transaction: &rusqlite::Transaction<'_>,
    event: &GenerationEvent,
    output_bytes: usize,
) -> Result<bool, StoreError> {
    let (checkpoint_sequence, partial_bytes): (i64, usize) = transaction.query_row("SELECT checkpoint_sequence,length(CAST(partial_text AS BLOB))+length(CAST(partial_reasoning AS BLOB)) FROM runs WHERE id=?1", [&event.run_id], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(
        event.sequence.saturating_sub(checkpoint_sequence as u64) >= 16
            || output_bytes.saturating_sub(partial_bytes) >= CHECKPOINT_BYTES,
    )
}

fn content_since_checkpoint(
    connection: &Connection,
    run_id: &str,
) -> Result<(String, String), StoreError> {
    let (checkpoint_sequence, mut text, mut reasoning): (i64, String, String) = connection
        .query_row(
            "SELECT checkpoint_sequence,partial_text,partial_reasoning FROM runs WHERE id=?1",
            [run_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
    let mut statement = connection.prepare(
        "SELECT event_json FROM run_events WHERE run_id=?1 AND sequence>?2 ORDER BY sequence",
    )?;
    let rows = statement.query_map(params![run_id, checkpoint_sequence], |row| {
        row.get::<_, String>(0)
    })?;
    for row in rows {
        let event: GenerationEvent = serde_json::from_str(&row?)
            .map_err(|_| StoreError("Stored generation event is invalid.".into()))?;
        match event.event {
            GenerationEventKind::TextDelta { text: delta } => text.push_str(&delta),
            GenerationEventKind::ReasoningDelta { text: delta } => reasoning.push_str(&delta),
            GenerationEventKind::Completed {
                final_text: Some(final_text),
                ..
            } => text = final_text,
            _ => {}
        }
        if text.len() > MAX_GENERATED_OUTPUT_BYTES || reasoning.len() > MAX_GENERATED_OUTPUT_BYTES {
            return Err(StoreError(
                "Generation output exceeded the configured limit.".into(),
            ));
        }
    }
    Ok((text, reasoning))
}

/// One `widget` part per persisted `widget_ready` event, in sequence order.
/// The event payload is the only source; replay never calls the plugin.
fn widget_parts_for_run(
    transaction: &rusqlite::Transaction<'_>,
    run_id: &str,
    now: i64,
) -> Result<Vec<serde_json::Value>, StoreError> {
    let mut statement = transaction
        .prepare("SELECT event_json FROM run_events WHERE run_id=?1 ORDER BY sequence")?;
    let rows = statement.query_map([run_id], |row| row.get::<_, String>(0))?;
    let mut parts = Vec::new();
    for row in rows {
        let Ok(event) = serde_json::from_str::<GenerationEvent>(&row?) else {
            continue;
        };
        let GenerationEventKind::WidgetReady {
            widget_id,
            plugin_id,
            resource_uri,
            tool_call_id,
            tool_name,
            input,
            content_text,
            structured_content,
            meta,
            ui_meta,
        } = event.event
        else {
            continue;
        };
        let part = serde_json::json!({
            "type": "widget",
            "widget_id": widget_id,
            "plugin_id": plugin_id,
            "resource_uri": resource_uri,
            "tool_call_id": tool_call_id,
            "tool_name": tool_name,
            "input": input,
            "content_text": content_text,
            "structured_content": structured_content,
            "meta": meta,
            "ui_meta": ui_meta,
            "created_at_ms": now,
        });
        if serde_json::to_vec(&part).is_ok_and(|encoded| encoded.len() <= MAX_WIDGET_PART_BYTES) {
            parts.push(part);
            if parts.len() >= MAX_WIDGETS_PER_MESSAGE {
                break;
            }
        }
    }
    Ok(parts)
}

fn commit_assistant_message(
    transaction: &rusqlite::Transaction<'_>,
    run_id: &str,
    content: &str,
    research_paper: Option<&ResearchPaperArtifact>,
    reasoning: &str,
    gaps: &[String],
    incomplete: Option<(&str, &str)>,
) -> Result<(), StoreError> {
    let (conversation_id, branch_id, parent_id, memory_snapshot, run_started_at): (
        String,
        String,
        String,
        Option<String>,
        i64,
    ) = transaction.query_row(
        "SELECT conversation_id,branch_id,parent_message_id,memory_snapshot_json,created_at_ms FROM runs WHERE id=?1",
        [run_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
    )?;
    let message_id = Uuid::new_v4().to_string();
    let now = now_ms();
    let widget_parts = widget_parts_for_run(transaction, run_id, now)?;
    let mut parts = vec![serde_json::json!({ "type":"text", "text": content })];
    // Widget parts sit immediately after the text part so the rendered answer
    // keeps prose first and the widget cards follow.
    for (offset, part) in widget_parts.into_iter().enumerate() {
        parts.insert(1 + offset, part);
    }
    let mut memory_part = None;
    if let Some(encoded) = memory_snapshot
        && let Ok(snapshot) = serde_json::from_str::<MemorySnapshot>(&encoded)
        && snapshot.status == "ok"
        && !snapshot.items.is_empty()
    {
        let items = snapshot
            .items
            .iter()
            .take(MAX_MEMORY_SOURCES_ITEMS)
            .map(|item| {
                serde_json::json!({
                    "id": item.id,
                    "title": item.title,
                    "kind": item.kind,
                    "scope": item.scope,
                })
            })
            .collect::<Vec<_>>();
        let part = serde_json::json!({ "type":"memory_sources", "items": items });
        if serde_json::to_string(&part)
            .map(|value| value.len() <= MAX_MEMORY_SOURCES_BYTES)
            .unwrap_or(false)
        {
            memory_part = Some((part, snapshot.item_ids.clone()));
        }
    }
    if let Some((part, item_ids)) = memory_part {
        parts.push(part);
        for item_id in item_ids.iter().take(64) {
            transaction.execute(
                "UPDATE memories SET last_used_at_ms=?2,use_count=use_count+1 WHERE id=?1",
                params![item_id, now],
            )?;
        }
    }
    if let Some(work) = work_trace_part(transaction, run_id, reasoning, run_started_at, now)? {
        parts.push(work);
    }
    if let Some(paper) = research_paper {
        parts.push(serde_json::json!({
            "type": "research_paper",
            "attachment_id": paper.attachment_id,
            "name": paper.name,
            "media_type": "application/pdf",
            "bytes": paper.bytes,
            "title": paper.title,
            "cited_sources": paper.cited_sources,
            "source_count": paper.source_count,
            "verification": paper.verification,
        }));
    }
    let mut seen_gaps = HashSet::new();
    let gap_items = gaps
        .iter()
        .filter_map(|gap| {
            let gap = gap.trim();
            if gap.is_empty() {
                return None;
            }
            let gap = gap.chars().take(MAX_GAP_CHARS).collect::<String>();
            seen_gaps.insert(gap.clone()).then_some(gap)
        })
        .take(MAX_GAP_ITEMS)
        .collect::<Vec<_>>();
    if !gap_items.is_empty() {
        parts.push(serde_json::json!({ "type": "gaps", "items": gap_items }));
    }
    if let Some((code, message)) = incomplete {
        parts.push(serde_json::json!({
            "type": "generation_incomplete",
            "code": code.chars().take(MAX_INCOMPLETE_CHARS).collect::<String>(),
            "message": message.chars().take(MAX_INCOMPLETE_CHARS).collect::<String>(),
        }));
    }
    for bundle in load_research_bundles_tx(transaction, run_id)? {
        let part = bundle.to_message_part();
        if serde_json::to_string(&part)
            .map(|encoded| encoded.len() <= MAX_RESEARCH_BUNDLE_PART_BYTES)
            .unwrap_or(false)
        {
            parts.push(part);
        }
    }
    let content_json = serde_json::Value::Array(parts).to_string();
    transaction.execute("INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES(?1,?2,?3,?4,'assistant',?5,?6)", params![message_id, conversation_id, branch_id, parent_id, content_json, now])?;
    if let Some(paper) = research_paper {
        transaction.execute(
            "INSERT INTO message_attachments(message_id,attachment_id) VALUES(?1,?2)",
            params![message_id, paper.attachment_id],
        )?;
    }
    transaction.execute(
        "UPDATE branches SET tip_message_id=?2 WHERE id=?1",
        params![branch_id, message_id],
    )?;
    transaction.execute(
        "UPDATE conversations SET updated_at_ms=?2 WHERE id=?1",
        params![conversation_id, now],
    )?;
    Ok(())
}

fn load_research_bundles_tx(
    transaction: &rusqlite::Transaction<'_>,
    run_id: &str,
) -> Result<Vec<ResearchBundle>, StoreError> {
    let mut statement = transaction.prepare(
        "SELECT bundle_json FROM research_bundles WHERE run_id=?1 ORDER BY created_at_ms,id",
    )?;
    let rows = statement.query_map([run_id], |row| row.get::<_, String>(0))?;
    let mut bundles = Vec::new();
    for row in rows {
        bundles.push(parse_research_bundle(&row?)?);
    }
    Ok(bundles)
}

fn parse_research_bundle(encoded: &str) -> Result<ResearchBundle, StoreError> {
    serde_json::from_str(encoded)
        .map_err(|_| StoreError("Stored research bundle is invalid.".into()))
}

fn work_trace_part(
    transaction: &rusqlite::Transaction<'_>,
    run_id: &str,
    reasoning: &str,
    run_started_at: i64,
    finished_at: i64,
) -> Result<Option<serde_json::Value>, StoreError> {
    let mut statement = transaction.prepare(
        "SELECT event_json,created_at_ms FROM run_events WHERE run_id=?1 ORDER BY sequence",
    )?;
    let rows = statement.query_map([run_id], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
    })?;
    let mut events = Vec::new();
    let mut events_truncated = false;
    for row in rows {
        let (encoded, event_at) = row?;
        let Ok(event) = serde_json::from_str::<GenerationEvent>(&encoded) else {
            continue;
        };
        let GenerationEventKind::ToolActivity {
            phase,
            label,
            aspect_id,
            ..
        } = event.event
        else {
            continue;
        };
        if events.len() == MAX_WORK_EVENTS {
            events_truncated = true;
            break;
        }
        let mut event = serde_json::json!({
            "phase": phase,
            "label": label,
            "at_ms": (event_at - run_started_at).max(0),
        });
        if let Some(aspect_id) = aspect_id {
            event["aspect_id"] = serde_json::Value::String(aspect_id);
        }
        events.push(event);
    }
    let duration_ms = (finished_at - run_started_at).max(0);
    let reasoning = reasoning.trim();
    if duration_ms < 2_000 && reasoning.is_empty() && events.is_empty() {
        return Ok(None);
    }
    let mut chars = reasoning.chars();
    let reasoning_text = chars
        .by_ref()
        .take(MAX_WORK_REASONING_CHARS)
        .collect::<String>();
    let reasoning_truncated = chars.next().is_some();
    Ok(Some(serde_json::json!({
        "type": "work",
        "duration_ms": duration_ms,
        "reasoning": reasoning_text,
        "reasoning_truncated": reasoning_truncated,
        "events": events,
        "events_truncated": events_truncated,
    })))
}

fn first_text(content: &str) -> String {
    content
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .chars()
        .take(80)
        .collect()
}

fn escape_fts_query(query: &str) -> Option<String> {
    let terms: Vec<String> = query
        .split_whitespace()
        .filter(|term| term.chars().any(char::is_alphanumeric))
        .map(|term| format!("\"{}\"", term.replace('"', "\"\"")))
        .collect();
    (!terms.is_empty()).then(|| terms.join(" AND "))
}

fn memory_terms(query: &str) -> Vec<String> {
    const STOPWORDS: [&str; 56] = [
        "the", "and", "for", "with", "that", "this", "from", "what", "when", "where", "which",
        "who", "how", "does", "did", "was", "were", "are", "is", "be", "been", "being", "owner",
        "project", "chat", "memory", "now", "use", "uses", "used", "using", "about", "into",
        "over", "under", "have", "has", "had", "can", "could", "should", "would", "will", "your",
        "you", "their", "there", "here", "they", "them", "then", "than", "also", "just", "very",
        "some",
    ];
    let mut terms = Vec::new();
    for term in query
        .split(|character: char| !character.is_alphanumeric())
        .map(|term| term.trim().to_lowercase())
        .filter(|term| term.chars().count() >= 3 && !STOPWORDS.contains(&term.as_str()))
    {
        if !terms.contains(&term) {
            terms.push(term);
        }
        if terms.len() >= 12 {
            break;
        }
    }
    terms
}

fn memory_fts_query(query: &str) -> Option<String> {
    let terms = memory_terms(query);
    (!terms.is_empty()).then(|| {
        terms
            .iter()
            .map(|term| format!("\"{}\"", term.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" OR ")
    })
}

fn is_temporal_query(query: &str) -> bool {
    let lower = query.to_lowercase();
    [
        "used to",
        "previously",
        "formerly",
        "last year",
        "last month",
        "in the past",
        "before",
        "history of",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
        || lower
            .split(|character: char| !character.is_alphanumeric())
            .any(|token| token.len() == 4 && token.chars().all(|c| c.is_ascii_digit()))
}

fn bounded_optional(value: Option<String>, limit: usize) -> Result<Option<String>, StoreError> {
    match value {
        Some(value) if value.is_empty() => Ok(None),
        Some(value) if value.len() > limit => Err(StoreError(
            "A memory metadata field exceeded its size limit.".into(),
        )),
        other => Ok(other),
    }
}

fn normalize_memory_entities(entities: &[String]) -> Result<Vec<String>, StoreError> {
    if entities.len() > MAX_MEMORY_ENTITIES {
        return Err(StoreError(format!(
            "Memory may reference at most {MAX_MEMORY_ENTITIES} entities."
        )));
    }
    let mut normalized = Vec::new();
    let mut seen = HashSet::new();
    for entity in entities {
        let display = entity.split_whitespace().collect::<Vec<_>>().join(" ");
        if display.is_empty() {
            continue;
        }
        if display.len() > MAX_MEMORY_ENTITY_BYTES {
            return Err(StoreError(
                "A memory entity exceeded its size limit.".into(),
            ));
        }
        let key = display.to_lowercase();
        if seen.insert(key) {
            normalized.push(display);
        }
    }
    Ok(normalized)
}

fn validate_memory_fields(
    kind: &str,
    title: &str,
    content: &str,
    retrieval_keys: &str,
    confidence: f64,
    importance: i64,
    sensitivity: &str,
) -> Result<(), StoreError> {
    if !MEMORY_KINDS.contains(&kind) {
        return Err(StoreError("Unsupported memory kind.".into()));
    }
    if title.is_empty() || title.len() > MAX_MEMORY_TITLE_BYTES {
        return Err(StoreError(format!(
            "Memory title must contain 1 to {MAX_MEMORY_TITLE_BYTES} bytes."
        )));
    }
    if content.is_empty() || content.len() > MAX_MEMORY_CONTENT_BYTES {
        return Err(StoreError(format!(
            "Memory content must contain 1 to {MAX_MEMORY_CONTENT_BYTES} bytes."
        )));
    }
    if retrieval_keys.len() > MAX_MEMORY_KEYS_BYTES {
        return Err(StoreError(
            "Memory retrieval keys exceeded their size limit.".into(),
        ));
    }
    if !(0.0..=1.0).contains(&confidence) {
        return Err(StoreError(
            "Memory confidence must be between 0 and 1.".into(),
        ));
    }
    if !(1..=5).contains(&importance) {
        return Err(StoreError(
            "Memory importance must be between 1 and 5.".into(),
        ));
    }
    if !MEMORY_SENSITIVITIES.contains(&sensitivity) {
        return Err(StoreError("Unsupported memory sensitivity.".into()));
    }
    Ok(())
}

fn memory_content_hash(title: &str, content: &str) -> String {
    let normalized = format!(
        "{}\n{}",
        title.trim().to_lowercase(),
        content.trim().to_lowercase()
    );
    Sha256::digest(normalized.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn validate_new_memory(input: &NewMemory) -> Result<(), StoreError> {
    match input.scope.as_str() {
        "global"
            if input
                .folder_id
                .as_deref()
                .is_some_and(|id| !id.trim().is_empty()) =>
        {
            return Err(StoreError(
                "Global memory cannot be assigned to a project.".into(),
            ));
        }
        "project"
            if input
                .folder_id
                .as_deref()
                .is_none_or(|id| id.trim().is_empty()) =>
        {
            return Err(StoreError("Project memory requires a project.".into()));
        }
        "global" | "project" => {}
        _ => return Err(StoreError("Unsupported memory scope.".into())),
    }
    let title = input.title.trim();
    let content = input.content.trim();
    let keys = input.retrieval_keys.as_deref().unwrap_or_default().trim();
    validate_memory_fields(
        &input.kind,
        title,
        content,
        keys,
        input.confidence.unwrap_or(0.9),
        input.importance.unwrap_or(3),
        input.sensitivity.as_deref().unwrap_or("normal"),
    )?;
    if input
        .origin
        .as_deref()
        .is_some_and(|origin| !MEMORY_ORIGINS.contains(&origin))
    {
        return Err(StoreError("Unsupported memory origin.".into()));
    }
    let _ = normalize_memory_entities(&input.entities)?;
    for value in [
        input.source_label.as_deref(),
        input.source_excerpt.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        if value.len() > 512 {
            return Err(StoreError(
                "Memory provenance exceeded its size limit.".into(),
            ));
        }
    }
    if credential_like(title) || credential_like(content) || credential_like(keys) {
        return Err(StoreError(
            "Credential-like content cannot be stored as memory.".into(),
        ));
    }
    Ok(())
}

fn validate_memory_record(memory: &MemoryItem) -> Result<(), StoreError> {
    validate_memory_fields(
        &memory.kind,
        &memory.title,
        &memory.content,
        &memory.retrieval_keys,
        memory.confidence,
        memory.importance,
        &memory.sensitivity,
    )?;
    if !MEMORY_SCOPES.contains(&memory.scope.as_str())
        || !MEMORY_STATUSES.contains(&memory.status.as_str())
        || !MEMORY_ORIGINS.contains(&memory.origin.as_str())
    {
        return Err(StoreError(
            "Export contains an invalid memory record.".into(),
        ));
    }
    if memory
        .valid_to_ms
        .is_some_and(|end| end <= memory.valid_from_ms)
        || (memory.status == "superseded" && memory.valid_to_ms.is_none())
        || memory.entities.len() > MAX_MEMORY_ENTITIES
        || memory
            .entities
            .iter()
            .any(|entity| entity.is_empty() || entity.len() > MAX_MEMORY_ENTITY_BYTES)
        || memory
            .source_label
            .as_ref()
            .is_some_and(|value| value.len() > 300)
        || memory
            .source_excerpt
            .as_ref()
            .is_some_and(|value| value.len() > 512)
    {
        return Err(StoreError(
            "Export contains an invalid memory record.".into(),
        ));
    }
    Ok(())
}

/// Refuse accidental storage of secrets. This deliberately looks for value
/// shapes (prefixes, bearer tokens, `name: value` assignments) instead of
/// rejecting ordinary prose that merely mentions "password".
fn credential_like(text: &str) -> bool {
    let lower = text.to_lowercase();
    if lower.contains("-----begin ") && lower.contains("private key-----") {
        return true;
    }
    for prefix in [
        "sk-",
        "ghp_",
        "github_pat_",
        "xoxb-",
        "xoxp-",
        "AKIA",
        "eyJ",
    ] {
        let needle = prefix.to_lowercase();
        let mut start = 0;
        while let Some(found) = lower[start..].find(&needle) {
            let index = start + found + needle.len();
            let token_len = lower[index..]
                .chars()
                .take_while(|character| {
                    character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.' | '=')
                })
                .count();
            if token_len >= 16 {
                return true;
            }
            start = index;
            if start >= lower.len() {
                break;
            }
        }
    }
    for keyword in [
        "api_key",
        "apikey",
        "api key",
        "password",
        "passwd",
        "secret",
        "access token",
    ] {
        let mut start = 0;
        while let Some(found) = lower[start..].find(keyword) {
            let index = start + found + keyword.len();
            let rest = lower[index..].trim_start();
            let Some(rest) = rest.strip_prefix([':', '=']) else {
                start = index;
                continue;
            };
            let value = rest.trim_start();
            let value_len = value
                .chars()
                .take_while(|character| !character.is_whitespace())
                .count();
            if value_len >= 8 {
                return true;
            }
            start = index;
            if start >= lower.len() {
                break;
            }
        }
    }
    false
}

/// Public boundary check used by automatic extraction before a batch is
/// accepted. The canonical store still refuses credential-like content.
pub fn memory_content_looks_secret(text: &str) -> bool {
    credential_like(text)
}

const MEMORY_COLUMNS: &str = "id,scope,folder_id,kind,title,content,retrieval_keys,confidence,importance,sensitivity,pinned,origin,status,valid_from_ms,valid_to_ms,superseded_by,source_conversation_id,source_message_id,source_run_id,source_label,source_excerpt,created_at_ms,updated_at_ms,last_used_at_ms,use_count,user_edited,content_hash";

fn row_memory(row: &rusqlite::Row<'_>) -> rusqlite::Result<MemoryItem> {
    Ok(MemoryItem {
        id: row.get(0)?,
        scope: row.get(1)?,
        folder_id: row.get(2)?,
        kind: row.get(3)?,
        title: row.get(4)?,
        content: row.get(5)?,
        retrieval_keys: row.get(6)?,
        confidence: row.get(7)?,
        importance: row.get(8)?,
        sensitivity: row.get(9)?,
        pinned: row.get::<_, i64>(10)? != 0,
        origin: row.get(11)?,
        status: row.get(12)?,
        valid_from_ms: row.get(13)?,
        valid_to_ms: row.get(14)?,
        superseded_by: row.get(15)?,
        source_conversation_id: row.get(16)?,
        source_message_id: row.get(17)?,
        source_run_id: row.get(18)?,
        source_label: row.get(19)?,
        source_excerpt: row.get(20)?,
        entities: Vec::new(),
        created_at_ms: row.get(21)?,
        updated_at_ms: row.get(22)?,
        last_used_at_ms: row.get(23)?,
        use_count: row.get(24)?,
        user_edited: row.get::<_, i64>(25)? != 0,
        content_hash: row.get(26)?,
    })
}

fn load_memory_entities(
    connection: &Connection,
    memory_id: &str,
) -> Result<Vec<String>, StoreError> {
    let mut statement = connection
        .prepare("SELECT display FROM memory_entities WHERE memory_id=?1 ORDER BY entity")?;
    Ok(statement
        .query_map([memory_id], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?)
}

fn load_memory(connection: &Connection, memory_id: &str) -> Result<Option<MemoryItem>, StoreError> {
    let mut memory = connection
        .query_row(
            &format!("SELECT {MEMORY_COLUMNS} FROM memories WHERE id=?1"),
            [memory_id],
            row_memory,
        )
        .optional()?;
    if let Some(item) = memory.as_mut() {
        item.entities = load_memory_entities(connection, memory_id)?;
    }
    Ok(memory)
}

fn load_memory_tx(
    transaction: &rusqlite::Transaction<'_>,
    memory_id: &str,
) -> Result<Option<MemoryItem>, StoreError> {
    load_memory(transaction, memory_id)
}

fn row_memory_job(row: &rusqlite::Row<'_>) -> rusqlite::Result<MemoryJob> {
    Ok(MemoryJob {
        id: row.get(0)?,
        conversation_id: row.get(1)?,
        branch_id: row.get(2)?,
        through_message_id: row.get(3)?,
        run_id: row.get(4)?,
        model_connection_id: row.get(5)?,
        model_id: row.get(6)?,
        state: row.get(7)?,
        attempts: row.get(8)?,
        idempotency_key: row.get(9)?,
        next_attempt_at_ms: row.get(10)?,
        first_queued_at_ms: row.get(11)?,
        last_error: row.get(12)?,
        created_at_ms: row.get(13)?,
        updated_at_ms: row.get(14)?,
    })
}

fn load_memory_job(connection: &Connection, id: &str) -> Result<Option<MemoryJob>, StoreError> {
    Ok(connection
        .query_row(
            "SELECT id,conversation_id,branch_id,through_message_id,run_id,model_connection_id,model_id,state,attempts,idempotency_key,next_attempt_at_ms,first_queued_at_ms,last_error,created_at_ms,updated_at_ms FROM memory_jobs WHERE id=?1",
            [id],
            row_memory_job,
        )
        .optional()?)
}

fn collect_memory_scores(
    connection: &Connection,
    folder_id: Option<&str>,
    fts: Option<&str>,
    terms: &[String],
    now: i64,
    boost: f64,
    temporal: bool,
) -> Result<Vec<MemoryScore>, StoreError> {
    let scope = if folder_id.is_some() {
        "project"
    } else {
        "global"
    };
    let folder = folder_id.map(str::to_owned);
    let mut ids: Vec<String> = Vec::new();
    if let Some(fts) = fts {
        let mut statement = connection.prepare("SELECT m.id FROM memory_fts f JOIN memories m ON m.id=f.memory_id WHERE memory_fts MATCH ?1 AND m.scope=?2 AND ((?3 IS NULL AND m.folder_id IS NULL) OR (?3 IS NOT NULL AND m.folder_id=?3)) AND ((?5 AND ((m.status='active' AND m.valid_from_ms<=?4 AND (m.valid_to_ms IS NULL OR m.valid_to_ms>?4)) OR (m.status='superseded' AND m.valid_from_ms<=?4))) OR (NOT ?5 AND m.status='active' AND m.valid_from_ms<=?4 AND (m.valid_to_ms IS NULL OR m.valid_to_ms>?4))) ORDER BY bm25(memory_fts), m.importance DESC, m.updated_at_ms DESC LIMIT 24")?;
        let rows = statement.query_map(params![fts, scope, folder, now, temporal], |row| {
            row.get::<_, String>(0)
        })?;
        for row in rows {
            let id = row?;
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    let mut statement = connection.prepare("SELECT m.id FROM memories m WHERE m.scope=?1 AND ((?2 IS NULL AND m.folder_id IS NULL) OR (?2 IS NOT NULL AND m.folder_id=?2)) AND ((?4 AND ((m.status='active' AND m.valid_from_ms<=?3 AND (m.valid_to_ms IS NULL OR m.valid_to_ms>?3)) OR (m.status='superseded' AND m.valid_from_ms<=?3))) OR (NOT ?4 AND m.status='active' AND m.valid_from_ms<=?3 AND (m.valid_to_ms IS NULL OR m.valid_to_ms>?3))) AND (m.pinned=1 OR m.kind='profile') ORDER BY m.pinned DESC, (m.kind='profile') DESC, m.importance DESC, m.updated_at_ms DESC LIMIT 8")?;
    let rows = statement.query_map(params![scope, folder, now, temporal], |row| {
        row.get::<_, String>(0)
    })?;
    for row in rows {
        let id = row?;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    let mut scored = Vec::new();
    for id in ids {
        let Some(item) = load_memory(connection, &id)? else {
            continue;
        };
        let mut score = if item.pinned || item.kind == "profile" {
            500.0 + item.importance as f64 * 10.0
        } else {
            100.0 + item.importance as f64 * 2.0
        };
        let overlap = terms
            .iter()
            .filter(|term| {
                item.entities
                    .iter()
                    .any(|entity| entity.to_lowercase().contains(term.as_str()))
                    || item.retrieval_keys.to_lowercase().contains(term.as_str())
            })
            .count();
        score += (overlap as f64 * 3.0).min(12.0);
        let age_days = (now - item.updated_at_ms).max(0) as f64 / 86_400_000.0;
        score += 3.0 / (1.0 + age_days / 30.0);
        if item.pinned {
            score += 50.0;
        }
        if item.status == "superseded" {
            score -= 80.0;
        }
        scored.push(MemoryScore {
            item,
            score: score + boost,
        });
    }
    Ok(scored)
}

fn load_all_memories(connection: &Connection) -> Result<Vec<MemoryItem>, StoreError> {
    let mut statement = connection.prepare(&format!(
        "SELECT {MEMORY_COLUMNS} FROM memories ORDER BY created_at_ms,id"
    ))?;
    let ids = statement
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    ids.iter()
        .map(|id| {
            load_memory(connection, id)?
                .ok_or_else(|| StoreError("Stored memory disappeared.".into()))
        })
        .collect()
}

fn insert_memory_entities(
    connection: &Connection,
    memory_id: &str,
    entities: &[String],
) -> Result<(), StoreError> {
    for entity in entities {
        let display = entity.split_whitespace().collect::<Vec<_>>().join(" ");
        if display.is_empty() {
            continue;
        }
        let key = display.to_lowercase();
        connection.execute(
            "INSERT OR IGNORE INTO memory_entities(memory_id,entity,display) VALUES(?1,?2,?3)",
            params![memory_id, key, display],
        )?;
    }
    Ok(())
}

fn rebuild_memory_fts(connection: &Connection) -> Result<(), StoreError> {
    connection.execute("DELETE FROM memory_fts", [])?;
    connection.execute("INSERT INTO memory_fts(memory_id,title,content,retrieval_keys,entities) SELECT m.id,m.title,m.content,m.retrieval_keys,coalesce((SELECT group_concat(entity,' ') FROM memory_entities WHERE memory_id=m.id),'') FROM memories m", [])?;
    Ok(())
}

fn checksum(data: &ExportData) -> Result<String, StoreError> {
    let serialized =
        serde_json::to_vec(data).map_err(|_| StoreError("Cannot serialize export data.".into()))?;
    Ok(Sha256::digest(serialized)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

fn message_attachment_ids(content_json: &str) -> Result<Vec<String>, StoreError> {
    let parts = serde_json::from_str::<serde_json::Value>(content_json)
        .map_err(|_| StoreError("Import contains invalid message content.".into()))?;
    Ok(parts
        .as_array()
        .into_iter()
        .flatten()
        .filter(|part| {
            matches!(
                part.get("type").and_then(serde_json::Value::as_str),
                Some("attachment" | "research_paper")
            )
        })
        .filter_map(|part| {
            part.get("attachment_id")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        })
        .collect())
}

fn validate_attachment_availability(
    connection: &Connection,
    messages: &[MessageRecord],
) -> Result<(), StoreError> {
    for message in messages {
        for attachment_id in message_attachment_ids(&message.content_json)? {
            let exists: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM attachments WHERE id=?1)",
                [&attachment_id],
                |row| row.get(0),
            )?;
            if !exists {
                return Err(StoreError("Import references local attachments that are not present. Copy the attachment object store before importing this bundle.".into()));
            }
        }
    }
    Ok(())
}

fn content_has_widget_part(content_json: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(content_json)
        .ok()
        .and_then(|value| value.as_array().cloned())
        .is_some_and(|parts| {
            parts
                .iter()
                .any(|part| part.get("type").and_then(serde_json::Value::as_str) == Some("widget"))
        })
}

fn is_valid_plugin_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
        })
}

fn is_valid_widget_resource_uri(uri: &str) -> bool {
    uri.len() <= 1024
        && uri.starts_with("ui://")
        && !uri
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
}

/// Structural validation for a persisted `widget` part. Any failure drops the
/// part with a counted warning; it never fails the import.
fn widget_part_is_valid(part: &serde_json::Value) -> bool {
    let string_field = |name: &str, max: usize| {
        part.get(name)
            .and_then(serde_json::Value::as_str)
            .is_some_and(|value| !value.is_empty() && value.len() <= max)
    };
    let object_field = |name: &str| {
        part.get(name)
            .is_none_or(|value| value.is_null() || value.is_object())
    };
    string_field("widget_id", 256)
        && string_field("tool_call_id", 256)
        && string_field("tool_name", 128)
        && part
            .get("plugin_id")
            .and_then(serde_json::Value::as_str)
            .is_some_and(is_valid_plugin_id)
        && part
            .get("resource_uri")
            .and_then(serde_json::Value::as_str)
            .is_some_and(is_valid_widget_resource_uri)
        && part
            .get("content_text")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|text| text.len() <= 64 * 1024)
        && part.get("input").is_none_or(serde_json::Value::is_object)
        && object_field("structured_content")
        && object_field("meta")
        && object_field("ui_meta")
        && serde_json::to_vec(part).is_ok_and(|encoded| encoded.len() <= MAX_WIDGET_PART_BYTES)
}

fn widget_event_is_valid(kind: &GenerationEventKind) -> bool {
    let GenerationEventKind::WidgetReady {
        widget_id,
        plugin_id,
        resource_uri,
        tool_call_id,
        tool_name,
        input,
        content_text,
        structured_content,
        meta,
        ..
    } = kind
    else {
        return true;
    };
    !widget_id.is_empty()
        && widget_id.len() <= 256
        && is_valid_plugin_id(plugin_id)
        && is_valid_widget_resource_uri(resource_uri)
        && !tool_call_id.is_empty()
        && tool_call_id.len() <= 256
        && !tool_name.is_empty()
        && tool_name.len() <= 128
        && input.is_object()
        && content_text.len() <= 64 * 1024
        && (structured_content.is_null() || structured_content.is_object())
        && (meta.is_null() || meta.is_object())
}

fn importable_widget_event(event: &GenerationEvent, format_version: u32) -> bool {
    format_version >= 5
        && widget_event_is_valid(&event.event)
        && serde_json::to_vec(event).is_ok_and(|encoded| encoded.len() <= MAX_WIDGET_EVENT_BYTES)
}

/// Remove malformed (or pre-format-5) widget parts from one message, returning
/// the rewritten `content_json` and the number of parts dropped.
fn sanitize_widget_parts(content_json: &str, format_version: u32) -> (String, usize) {
    let Ok(mut value) = serde_json::from_str::<serde_json::Value>(content_json) else {
        return (content_json.to_owned(), 0);
    };
    let Some(parts) = value.as_array_mut() else {
        return (content_json.to_owned(), 0);
    };
    let before = parts.len();
    parts.retain(|part| {
        if part.get("type").and_then(serde_json::Value::as_str) != Some("widget") {
            return true;
        }
        format_version >= 5 && widget_part_is_valid(part)
    });
    let dropped = before.saturating_sub(parts.len());
    if dropped == 0 {
        return (content_json.to_owned(), 0);
    }
    (value.to_string(), dropped)
}

fn validate_export(bundle: &ExportBundle) -> Result<ImportPreview, StoreError> {
    if !matches!(bundle.format_version, 1..=6)
        || bundle.data.format_version != bundle.format_version
    {
        return Err(StoreError("Unsupported export format version.".into()));
    }
    if checksum(&bundle.data)? != bundle.sha256 {
        return Err(StoreError(
            "Export checksum does not match its contents.".into(),
        ));
    }
    let mut preview = ImportPreview {
        conversations: bundle.data.conversations.len(),
        branches: bundle.data.branches.len(),
        messages: bundle.data.messages.len(),
        runs: bundle.data.runs.len(),
        memories: bundle.data.memories.len(),
        widget_snapshots: 0,
        dropped_widget_snapshots: 0,
        dropped_widgets: 0,
        existing_id_conflicts: 0,
    };
    if preview.conversations > 10_000
        || preview.branches > 100_000
        || preview.messages > 100_000
        || preview.runs > 100_000
        || bundle.data.events.len() > 1_000_000
        || bundle.data.folders.len() > 10_000
        || bundle.data.memories.len() > 20_000
    {
        return Err(StoreError(
            "Export exceeds the supported record limits.".into(),
        ));
    }
    let conversation_ids: HashSet<&str> = bundle
        .data
        .conversations
        .iter()
        .map(|item| item.conversation.id.as_str())
        .collect();
    let branch_ids: HashSet<&str> = bundle
        .data
        .branches
        .iter()
        .map(|item| item.id.as_str())
        .collect();
    let message_ids: HashSet<&str> = bundle
        .data
        .messages
        .iter()
        .map(|item| item.id.as_str())
        .collect();
    let run_ids: HashSet<&str> = bundle
        .data
        .runs
        .iter()
        .map(|item| item.id.as_str())
        .collect();
    let folder_ids: HashSet<&str> = bundle
        .data
        .folders
        .iter()
        .map(|item| item.id.as_str())
        .collect();
    let memory_ids: HashSet<&str> = bundle
        .data
        .memories
        .iter()
        .map(|item| item.id.as_str())
        .collect();
    let branches_by_id: HashMap<&str, &BranchRecord> = bundle
        .data
        .branches
        .iter()
        .map(|item| (item.id.as_str(), item))
        .collect();
    let messages_by_id: HashMap<&str, &MessageRecord> = bundle
        .data
        .messages
        .iter()
        .map(|item| (item.id.as_str(), item))
        .collect();
    let mut assignment_conversations = HashSet::new();
    let mut event_sequences = HashSet::new();
    if conversation_ids.len() != preview.conversations
        || branch_ids.len() != preview.branches
        || message_ids.len() != preview.messages
        || run_ids.len() != preview.runs
        || folder_ids.len() != bundle.data.folders.len()
        || memory_ids.len() != bundle.data.memories.len()
    {
        return Err(StoreError(
            "Export contains duplicate record identifiers.".into(),
        ));
    }
    for portable in &bundle.data.conversations {
        let c = &portable.conversation;
        if c.id.is_empty()
            || c.id.len() > 128
            || c.title.trim().is_empty()
            || c.title.len() > 160
            || branches_by_id
                .get(c.selected_branch_id.as_str())
                .is_none_or(|branch| branch.conversation_id != c.id)
        {
            return Err(StoreError(
                "Export contains an invalid conversation record.".into(),
            ));
        }
        if c.instructions
            .as_ref()
            .is_some_and(|text| text.is_empty() || text.len() > 8000)
        {
            return Err(StoreError(
                "Export contains invalid conversation instructions.".into(),
            ));
        }
        if c.folder_id
            .as_ref()
            .is_some_and(|id| !folder_ids.contains(id.as_str()))
        {
            return Err(StoreError(
                "Export contains an invalid conversation folder.".into(),
            ));
        }
    }
    for folder in &bundle.data.folders {
        if folder.name.trim().is_empty()
            || folder.name.len() > MAX_PROJECT_NAME_BYTES
            || !valid_project_key(&folder.icon)
            || !valid_project_key(&folder.color)
            || !FOLDER_MEMORY_MODES.contains(&folder.memory_mode.as_str())
            || folder
                .instructions
                .as_ref()
                .is_some_and(|text| text.is_empty() || text.len() > MAX_PROJECT_INSTRUCTIONS_BYTES)
        {
            return Err(StoreError(
                "Export contains an invalid project record.".into(),
            ));
        }
    }
    for branch in &bundle.data.branches {
        if !conversation_ids.contains(branch.conversation_id.as_str())
            || branch.tip_message_id.as_ref().is_some_and(|id| {
                messages_by_id
                    .get(id.as_str())
                    .is_none_or(|message| message.conversation_id != branch.conversation_id)
            })
            || branch.parent_branch_id.as_ref().is_some_and(|id| {
                branches_by_id
                    .get(id.as_str())
                    .is_none_or(|parent| parent.conversation_id != branch.conversation_id)
            })
            || branch.fork_message_id.as_ref().is_some_and(|id| {
                messages_by_id
                    .get(id.as_str())
                    .is_none_or(|message| message.conversation_id != branch.conversation_id)
            })
        {
            return Err(StoreError(
                "Export contains an invalid branch reference.".into(),
            ));
        }
    }
    for message in &bundle.data.messages {
        if !conversation_ids.contains(message.conversation_id.as_str())
            || branches_by_id
                .get(message.branch_id.as_str())
                .is_none_or(|branch| branch.conversation_id != message.conversation_id)
            || message.parent_id.as_ref().is_some_and(|id| {
                messages_by_id
                    .get(id.as_str())
                    .is_none_or(|parent| parent.conversation_id != message.conversation_id)
            })
            || !matches!(message.role.as_str(), "user" | "assistant" | "system")
            || message.content_json.len() > 16 * 1024 * 1024
            || serde_json::from_str::<serde_json::Value>(&message.content_json).is_err()
        {
            return Err(StoreError(
                "Export contains an invalid message record.".into(),
            ));
        }
        preview.dropped_widgets +=
            sanitize_widget_parts(&message.content_json, bundle.format_version).1;
    }
    for run in &bundle.data.runs {
        if !conversation_ids.contains(run.conversation_id.as_str())
            || branches_by_id
                .get(run.branch_id.as_str())
                .is_none_or(|branch| branch.conversation_id != run.conversation_id)
            || run.parent_message_id.as_ref().is_some_and(|id| {
                messages_by_id
                    .get(id.as_str())
                    .is_none_or(|message| message.conversation_id != run.conversation_id)
            })
            || run.id.is_empty()
            || run.id.len() > 128
            || run
                .instructions_snapshot
                .as_ref()
                .is_some_and(|text| text.is_empty() || text.len() > 8000)
            || run
                .project_instructions_snapshot
                .as_ref()
                .is_some_and(|text| text.is_empty() || text.len() > MAX_PROJECT_INSTRUCTIONS_BYTES)
            || run.memory_snapshot.as_ref().is_some_and(|text| {
                text.len() > 64 * 1024 || serde_json::from_str::<MemorySnapshot>(text).is_err()
            })
        {
            return Err(StoreError("Export contains an invalid run record.".into()));
        }
    }
    for memory in &bundle.data.memories {
        if validate_memory_record(memory).is_err()
            || memory
                .folder_id
                .as_ref()
                .is_some_and(|id| !folder_ids.contains(id.as_str()))
            || memory
                .superseded_by
                .as_ref()
                .is_some_and(|id| !memory_ids.contains(id.as_str()))
            || (memory.scope == "global" && memory.folder_id.is_some())
            || (memory.scope == "project" && memory.folder_id.is_none())
        {
            return Err(StoreError(
                "Export contains an invalid memory record.".into(),
            ));
        }
    }
    if bundle.format_version < 3 && !bundle.data.memories.is_empty() {
        return Err(StoreError(
            "Export format does not support memory records.".into(),
        ));
    }
    if bundle.format_version < 6
        && bundle.data.folders.iter().any(|folder| {
            folder.pinned
                || folder.icon != DEFAULT_PROJECT_ICON
                || folder.color != DEFAULT_PROJECT_COLOR
                || folder.instructions.is_some()
        })
    {
        return Err(StoreError(
            "Export format does not support project metadata.".into(),
        ));
    }
    if bundle.format_version < 6
        && bundle
            .data
            .runs
            .iter()
            .any(|run| run.project_instructions_snapshot.is_some())
    {
        return Err(StoreError(
            "Export format does not support project instructions.".into(),
        ));
    }
    if bundle.format_version < 4 && !bundle.data.widget_snapshots.is_empty() {
        return Err(StoreError(
            "Export format does not support widget snapshots.".into(),
        ));
    }
    let mut snapshot_keys = HashSet::new();
    let mut snapshot_bytes = 0usize;
    for snapshot in &bundle.data.widget_snapshots {
        if !message_ids.contains(snapshot.message_id.as_str()) {
            preview.dropped_widget_snapshots += 1;
            continue;
        }
        if snapshot.computed_at_ms < 0
            || !snapshot_keys.insert((&snapshot.message_id, &snapshot.widget_id))
        {
            return Err(StoreError(
                "Export contains an invalid widget snapshot.".into(),
            ));
        }
        let (columns_json, rows_json) = validate_widget_snapshot_parts(
            &snapshot.widget_id,
            &snapshot.spec_sha256,
            &snapshot.columns,
            &snapshot.rows,
            snapshot.row_count,
            snapshot.truncated,
        )
        .map_err(|_| StoreError("Export contains an invalid widget snapshot.".into()))?;
        snapshot_bytes =
            snapshot_bytes.saturating_add(columns_json.len().saturating_add(rows_json.len()));
        if snapshot_bytes > MAX_EXPORT_WIDGET_SNAPSHOT_BYTES {
            return Err(StoreError(
                "Export exceeds the widget snapshot size limit.".into(),
            ));
        }
        preview.widget_snapshots += 1;
    }
    for event in &bundle.data.events {
        if !run_ids.contains(event.run_id.as_str())
            || event.sequence == 0
            || event.version != GENERATION_EVENT_VERSION
            || !event_sequences.insert((event.run_id.as_str(), event.sequence))
            || (bundle.format_version == 1
                && matches!(
                    event.event,
                    GenerationEventKind::ToolCallsReady { .. }
                        | GenerationEventKind::ToolActivity { .. }
                ))
        {
            return Err(StoreError("Export contains an invalid run event.".into()));
        }
        if matches!(event.event, GenerationEventKind::WidgetReady { .. }) {
            if !importable_widget_event(event, bundle.format_version) {
                preview.dropped_widgets += 1;
            }
        } else if serde_json::to_vec(event).map_or(true, |encoded| encoded.len() > MAX_EVENT_BYTES)
        {
            return Err(StoreError("Export contains an invalid run event.".into()));
        }
    }
    if bundle.data.folder_assignments.iter().any(|item| {
        !conversation_ids.contains(item.conversation_id.as_str())
            || !folder_ids.contains(item.folder_id.as_str())
            || !assignment_conversations.insert(item.conversation_id.as_str())
    }) {
        return Err(StoreError(
            "Export contains an invalid folder assignment.".into(),
        ));
    }
    Ok(preview)
}

fn read_id_set(connection: &Connection, table: &str) -> Result<HashSet<String>, StoreError> {
    if !matches!(
        table,
        "folders" | "conversations" | "branches" | "messages" | "runs" | "memories"
    ) {
        return Err(StoreError("Invalid import table.".into()));
    }
    let mut statement = connection.prepare(&format!("SELECT id FROM {table}"))?;
    Ok(statement
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<HashSet<_>, _>>()?)
}

fn remap_id(id: &str, used: &mut HashSet<String>) -> String {
    if used.insert(id.to_owned()) {
        return id.to_owned();
    }
    loop {
        let candidate = Uuid::new_v4().to_string();
        if used.insert(candidate.clone()) {
            return candidate;
        }
    }
}

fn load_run(connection: &Connection, id: &str) -> Result<Option<RunRecord>, StoreError> {
    let mut run = connection.query_row("SELECT id,conversation_id,branch_id,parent_message_id,model_connection_id,model_id,status,last_sequence,partial_text,partial_reasoning,instructions_snapshot,project_instructions_snapshot,memory_snapshot_json,created_at_ms,updated_at_ms FROM runs WHERE id=?1", [id], row_run).optional()?;
    if let Some(record) = run.as_mut() {
        let (text, reasoning) = reconstruct_content_connection(connection, id)?;
        record.partial_text = text;
        record.partial_reasoning = reasoning;
    }
    Ok(run)
}

fn load_run_tx(
    transaction: &rusqlite::Transaction<'_>,
    id: &str,
) -> Result<Option<RunRecord>, StoreError> {
    let mut run = transaction.query_row("SELECT id,conversation_id,branch_id,parent_message_id,model_connection_id,model_id,status,last_sequence,partial_text,partial_reasoning,instructions_snapshot,project_instructions_snapshot,memory_snapshot_json,created_at_ms,updated_at_ms FROM runs WHERE id=?1", [id], row_run).optional()?;
    if let Some(record) = run.as_mut() {
        let (text, reasoning) = reconstruct_content_tx(transaction, id)?;
        record.partial_text = text;
        record.partial_reasoning = reasoning;
    }
    Ok(run)
}

fn reconstruct_content_connection(
    connection: &Connection,
    run_id: &str,
) -> Result<(String, String), StoreError> {
    let mut statement = connection
        .prepare("SELECT event_json FROM run_events WHERE run_id=?1 ORDER BY sequence")?;
    let rows = statement.query_map([run_id], |row| row.get::<_, String>(0))?;
    collect_content(rows)
}

fn reconstruct_content_tx(
    transaction: &rusqlite::Transaction<'_>,
    run_id: &str,
) -> Result<(String, String), StoreError> {
    let mut statement = transaction
        .prepare("SELECT event_json FROM run_events WHERE run_id=?1 ORDER BY sequence")?;
    let rows = statement.query_map([run_id], |row| row.get::<_, String>(0))?;
    collect_content(rows)
}

fn collect_content<I>(rows: I) -> Result<(String, String), StoreError>
where
    I: Iterator<Item = Result<String, rusqlite::Error>>,
{
    let mut text = String::new();
    let mut reasoning = String::new();
    for row in rows {
        let event: GenerationEvent = serde_json::from_str(&row?)
            .map_err(|_| StoreError("Stored generation event is invalid.".into()))?;
        match event.event {
            GenerationEventKind::TextDelta { text: delta } => text.push_str(&delta),
            GenerationEventKind::ReasoningDelta { text: delta } => reasoning.push_str(&delta),
            GenerationEventKind::Completed {
                final_text: Some(final_text),
                ..
            } => text = final_text,
            _ => {}
        }
    }
    Ok((text, reasoning))
}

fn row_conversation(row: &rusqlite::Row<'_>) -> rusqlite::Result<ConversationSummary> {
    Ok(ConversationSummary {
        id: row.get(0)?,
        title: row.get(1)?,
        created_at_ms: row.get(2)?,
        updated_at_ms: row.get(3)?,
        selected_branch_id: row.get(4)?,
        archived: row.get::<_, i64>(5)? != 0,
        pinned: row.get::<_, i64>(6)? != 0,
        folder_id: row.get(7)?,
        folder_name: row.get(8)?,
        instructions: row.get(9)?,
        model_web_search: row.get::<_, i64>(10)? != 0,
        memory_enabled: row.get::<_, i64>(11)? != 0,
        model_ui: row.get::<_, i64>(12)? != 0,
        model_plugins: row.get::<_, i64>(13)? != 0,
    })
}

/// The canonical folder/project column order. Every folder `SELECT` uses it.
const FOLDER_COLUMNS: &str = "id,name,created_at_ms,memory_mode,pinned,icon,color,instructions";

fn row_folder(row: &rusqlite::Row<'_>) -> rusqlite::Result<FolderRecord> {
    Ok(FolderRecord {
        id: row.get(0)?,
        name: row.get(1)?,
        created_at_ms: row.get(2)?,
        memory_mode: row.get(3)?,
        pinned: row.get::<_, i64>(4)? != 0,
        icon: row.get(5)?,
        color: row.get(6)?,
        instructions: row.get(7)?,
    })
}

/// `^[a-z][a-z0-9-]{0,31}$`. The store validates shape only; the client owns
/// the renderable catalog and falls back on an unknown but well-formed key.
fn valid_project_key(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.is_empty() || bytes.len() > MAX_PROJECT_KEY_BYTES {
        return false;
    }
    if !bytes[0].is_ascii_lowercase() {
        return false;
    }
    bytes[1..]
        .iter()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
}

/// Trimmed instruction text; an empty value maps to `NULL`.
fn trimmed_instruction(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// Current conversation and project instructions for one conversation, trimmed,
/// with empty values mapped to `None`. Used by every run-creation path so a run
/// snapshots exactly what the provider would have seen at that moment.
fn instruction_snapshots(
    connection: &Connection,
    conversation_id: &str,
) -> Result<(Option<String>, Option<String>), StoreError> {
    let row: Option<(Option<String>, Option<String>)> = connection
        .query_row(
            "SELECT c.instructions,f.instructions FROM conversations c LEFT JOIN conversation_folders cf ON cf.conversation_id=c.id LEFT JOIN folders f ON f.id=cf.folder_id WHERE c.id=?1",
            [conversation_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((conversation, project)) = row else {
        return Ok((None, None));
    };
    Ok((
        conversation.as_deref().and_then(trimmed_instruction),
        project.as_deref().and_then(trimmed_instruction),
    ))
}

fn row_branch(row: &rusqlite::Row<'_>) -> rusqlite::Result<BranchRecord> {
    Ok(BranchRecord {
        id: row.get(0)?,
        conversation_id: row.get(1)?,
        name: row.get(2)?,
        tip_message_id: row.get(3)?,
        created_at_ms: row.get(4)?,
        parent_branch_id: row.get(5)?,
        fork_message_id: row.get(6)?,
    })
}

fn row_message(row: &rusqlite::Row<'_>) -> rusqlite::Result<MessageRecord> {
    Ok(MessageRecord {
        id: row.get(0)?,
        conversation_id: row.get(1)?,
        branch_id: row.get(2)?,
        parent_id: row.get(3)?,
        role: row.get(4)?,
        content_json: row.get(5)?,
        created_at_ms: row.get(6)?,
    })
}

fn row_widget_snapshot(row: &rusqlite::Row<'_>) -> rusqlite::Result<WidgetSnapshot> {
    Ok(WidgetSnapshot {
        message_id: row.get(0)?,
        widget_id: row.get(1)?,
        spec_sha256: row.get(2)?,
        columns: serde_json::from_str::<serde_json::Value>(&row.get::<_, String>(3)?)
            .map_err(|_| rusqlite::Error::InvalidQuery)?,
        rows: serde_json::from_str::<serde_json::Value>(&row.get::<_, String>(4)?)
            .map_err(|_| rusqlite::Error::InvalidQuery)?,
        row_count: row.get(5)?,
        truncated: row.get::<_, i64>(6)? != 0,
        computed_at_ms: row.get(7)?,
    })
}

fn valid_widget_id(widget_id: &str) -> bool {
    let Some(suffix) = widget_id.strip_prefix("chart-") else {
        return false;
    };
    suffix.len() == 16
        && suffix
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

fn valid_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

/// Validates a snapshot payload and returns the exact JSON text stored in the
/// database. The same checks apply to a local write and an import.
fn validate_widget_snapshot_parts(
    widget_id: &str,
    spec_sha256: &str,
    columns: &serde_json::Value,
    rows: &serde_json::Value,
    row_count: i64,
    truncated: bool,
) -> Result<(String, String), StoreError> {
    if !valid_widget_id(widget_id) || !valid_sha256(spec_sha256) {
        return Err(StoreError("Invalid widget snapshot identity.".into()));
    }
    let Some(columns) = columns.as_array() else {
        return Err(StoreError(
            "Widget snapshot columns must be an array.".into(),
        ));
    };
    if columns.len() > MAX_WIDGET_SNAPSHOT_COLUMNS {
        return Err(StoreError(
            "Widget snapshot cannot exceed 64 columns.".into(),
        ));
    }
    let column_names: Vec<&str> = columns
        .iter()
        .map(|column| {
            column
                .as_str()
                .filter(|name| !name.is_empty() && name.len() <= 128)
                .ok_or_else(|| StoreError("Invalid widget snapshot column.".into()))
        })
        .collect::<Result<_, _>>()?;
    let Some(rows) = rows.as_array() else {
        return Err(StoreError("Widget snapshot rows must be an array.".into()));
    };
    if rows.len() > MAX_WIDGET_SNAPSHOT_ROWS {
        return Err(StoreError(
            "Widget snapshot exceeds the 2,000 row limit.".into(),
        ));
    }
    for row in rows {
        let Some(object) = row.as_object() else {
            return Err(StoreError(
                "Widget snapshot rows must be JSON objects.".into(),
            ));
        };
        for (key, value) in object {
            if !column_names.contains(&key.as_str())
                || !matches!(
                    value,
                    serde_json::Value::Null
                        | serde_json::Value::Bool(_)
                        | serde_json::Value::Number(_)
                        | serde_json::Value::String(_)
                )
            {
                return Err(StoreError("Invalid widget snapshot row value.".into()));
            }
        }
    }
    if !(0..=MAX_WIDGET_SNAPSHOT_ROW_COUNT).contains(&row_count)
        || (row_count as usize) < rows.len()
        || (!truncated && row_count as usize != rows.len())
    {
        return Err(StoreError("Invalid widget snapshot row count.".into()));
    }
    let columns_json = serde_json::to_string(columns)
        .map_err(|_| StoreError("Cannot encode widget snapshot columns.".into()))?;
    let rows_json = serde_json::to_string(rows)
        .map_err(|_| StoreError("Cannot encode widget snapshot rows.".into()))?;
    if columns_json.len().saturating_add(rows_json.len()) > MAX_WIDGET_SNAPSHOT_BYTES {
        return Err(StoreError(
            "Widget snapshot exceeds the 256 KiB limit.".into(),
        ));
    }
    Ok((columns_json, rows_json))
}

fn row_run(row: &rusqlite::Row<'_>) -> rusqlite::Result<RunRecord> {
    let status: String = row.get(6)?;
    let status = match status.as_str() {
        "queued" => RunStatus::Queued,
        "streaming" => RunStatus::Streaming,
        "completed" => RunStatus::Completed,
        "cancelled" => RunStatus::Cancelled,
        "failed" => RunStatus::Failed,
        "interrupted" => RunStatus::Interrupted,
        _ => return Err(rusqlite::Error::InvalidQuery),
    };
    Ok(RunRecord {
        id: row.get(0)?,
        conversation_id: row.get(1)?,
        branch_id: row.get(2)?,
        parent_message_id: row.get(3)?,
        model_connection_id: row.get(4)?,
        model_id: row.get(5)?,
        status,
        last_sequence: row.get::<_, i64>(7)? as u64,
        partial_text: row.get(8)?,
        partial_reasoning: row.get(9)?,
        instructions_snapshot: row.get(10)?,
        project_instructions_snapshot: row.get(11)?,
        memory_snapshot: row.get(12)?,
        created_at_ms: row.get(13)?,
        updated_at_ms: row.get(14)?,
    })
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(i64::MAX as u128) as i64
}

fn ensure_private_dir(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn set_private_file(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use eggui_core::{BundleClaim, BundleCoverage, BundleSource, BundleUsage};

    async fn new_store() -> (tempfile::TempDir, Store) {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path().join("eggui.sqlite3"))
            .await
            .unwrap();
        (directory, store)
    }

    fn event(run_id: &str, sequence: u64, event: GenerationEventKind) -> GenerationEvent {
        GenerationEvent {
            version: GENERATION_EVENT_VERSION,
            run_id: run_id.into(),
            sequence,
            event,
        }
    }

    async fn begin(store: &Store, conversation_id: &str) -> StartedRun {
        store
            .begin_run(BeginRun {
                conversation_id: conversation_id.into(),
                user_content: "Explain local storage".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec![],
                model_connection_id: "connection-a".into(),
                model_id: "model-a".into(),
            })
            .await
            .unwrap()
    }

    async fn completed_assistant(store: &Store, conversation_id: &str, text: &str) -> String {
        let started = begin(store, conversation_id).await;
        store
            .append_event(event(
                &started.run.id,
                1,
                GenerationEventKind::Completed {
                    finish_reason: Some("stop".into()),
                    final_text: Some(text.into()),
                    research_paper: None,
                    gaps: vec![],
                },
            ))
            .await
            .unwrap();
        store
            .get_conversation(conversation_id.into())
            .await
            .unwrap()
            .unwrap()
            .messages
            .into_iter()
            .rev()
            .find(|message| message.role == "assistant")
            .unwrap()
            .id
    }

    fn widget_snapshot_fixture(message_id: &str, widget_id: &str) -> NewWidgetSnapshot {
        NewWidgetSnapshot {
            message_id: message_id.into(),
            widget_id: widget_id.into(),
            spec_sha256: "a".repeat(64),
            columns: serde_json::json!(["month", "revenue"]),
            rows: serde_json::json!([{"month": "Jan", "revenue": 12}]),
            row_count: 1,
            truncated: false,
        }
    }

    fn bundle_fixture(id: &str) -> ResearchBundle {
        ResearchBundle {
            id: id.into(),
            question: "What changed?".into(),
            aspect: Some("architecture".into()),
            tier: "standard".into(),
            summary: "A bounded summary.".into(),
            claims: vec![BundleClaim {
                text: "A cited claim.".into(),
                source_ids: vec!["source-1".into()],
                confidence: "high".into(),
                conflicts: vec![],
            }],
            sources: vec![BundleSource {
                id: "source-1".into(),
                title: "Source".into(),
                url: "https://example.test/source".into(),
                role: "primary".into(),
                authority: "high".into(),
                confidence: "high".into(),
                relevance: "strong".into(),
                excerpt: "An excerpt.".into(),
            }],
            coverage: vec![BundleCoverage {
                aspect: "architecture".into(),
                status: "covered".into(),
                note: "Checked.".into(),
            }],
            gaps: vec![],
            provider_failures: vec![],
            queries_tried: vec!["fixture query".into()],
            elapsed_ms: 250,
            usage: BundleUsage::default(),
        }
    }

    #[tokio::test]
    async fn schema_is_idempotent_and_database_permissions_are_private() {
        let (directory, store) = new_store().await;
        assert!(store.list_conversations(20, 0).await.unwrap().is_empty());
        let reopened = Store::open(store.path().to_path_buf()).await.unwrap();
        assert!(reopened.integrity_check().await.unwrap());
        assert!(reopened.list_conversations(20, 0).await.unwrap().is_empty());
        let version: i64 = open_connection(store.path())
            .unwrap()
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, 15);
        assert_eq!(version, SCHEMA_VERSION);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(store.path())
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
            assert_eq!(
                std::fs::metadata(directory.path())
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o700
            );
        }
    }

    #[tokio::test]
    async fn web_search_is_on_by_default_and_the_global_setting_persists() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("conversations.sqlite3");
        let store = Store::open(path.clone()).await.unwrap();
        assert!(store.web_search_enabled().await.unwrap());
        let conversation = store.create_conversation().await.unwrap();
        assert!(conversation.model_web_search);
        store.set_web_search_enabled(false).await.unwrap();
        assert!(!store.web_search_enabled().await.unwrap());
        drop(store);
        let reopened = Store::open(path).await.unwrap();
        assert!(!reopened.web_search_enabled().await.unwrap());
        let conversation = reopened.create_conversation().await.unwrap();
        assert!(conversation.model_web_search);
    }

    #[tokio::test]
    async fn web_search_budget_settings_use_defaults_and_persist_overrides() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings.sqlite3");
        let store = Store::open(path.clone()).await.unwrap();
        assert_eq!(store.web_search_max_tier().await.unwrap(), "thorough");
        assert_eq!(
            store.web_search_standard_deadline_seconds().await.unwrap(),
            180
        );
        assert_eq!(
            store.web_search_thorough_deadline_seconds().await.unwrap(),
            600
        );
        assert_eq!(store.web_search_resolver_domains().await.unwrap(), "");
        store.set_web_search_max_tier("standard").await.unwrap();
        store
            .set_web_search_standard_deadline_seconds(60)
            .await
            .unwrap();
        store
            .set_web_search_thorough_deadline_seconds(1200)
            .await
            .unwrap();
        store
            .set_web_search_resolver_domains(" Example.COM, docs.example.com, example.com ,")
            .await
            .unwrap();
        drop(store);
        let reopened = Store::open(path).await.unwrap();
        assert_eq!(reopened.web_search_max_tier().await.unwrap(), "standard");
        assert_eq!(
            reopened
                .web_search_standard_deadline_seconds()
                .await
                .unwrap(),
            60
        );
        assert_eq!(
            reopened
                .web_search_thorough_deadline_seconds()
                .await
                .unwrap(),
            1200
        );
        assert_eq!(
            reopened.web_search_resolver_domains().await.unwrap(),
            "example.com,docs.example.com"
        );
        let connection = open_connection(reopened.path()).unwrap();
        connection
            .execute(
                "INSERT INTO app_settings(key,value) VALUES('web_search_max_tier','fast') ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                [],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO app_settings(key,value) VALUES('web_search_standard_deadline_seconds','soon') ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                [],
            )
            .unwrap();
        drop(connection);
        assert_eq!(reopened.web_search_max_tier().await.unwrap(), "thorough");
        assert_eq!(
            reopened
                .web_search_standard_deadline_seconds()
                .await
                .unwrap(),
            180
        );
    }

    #[tokio::test]
    async fn web_search_subagent_settings_use_defaults_and_persist() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("subagent-settings.sqlite3");
        let store = Store::open(path.clone()).await.unwrap();
        assert!(store.web_search_subagent_enabled().await.unwrap());
        assert_eq!(store.web_search_subagent_model().await.unwrap(), "");
        assert_eq!(store.web_search_subagent_max_global().await.unwrap(), 10);
        assert_eq!(store.web_search_subagent_max_per_run().await.unwrap(), 3);

        store.set_web_search_subagent_enabled(false).await.unwrap();
        store
            .set_web_search_subagent_model("connection-a:model-b")
            .await
            .unwrap();
        store.set_web_search_subagent_max_global(20).await.unwrap();
        store.set_web_search_subagent_max_per_run(5).await.unwrap();
        drop(store);

        let reopened = Store::open(path).await.unwrap();
        assert!(!reopened.web_search_subagent_enabled().await.unwrap());
        assert_eq!(
            reopened.web_search_subagent_model().await.unwrap(),
            "connection-a:model-b"
        );
        assert_eq!(reopened.web_search_subagent_max_global().await.unwrap(), 20);
        assert_eq!(reopened.web_search_subagent_max_per_run().await.unwrap(), 5);

        reopened
            .set_web_search_subagent_model(&"m".repeat(400))
            .await
            .unwrap();
        assert_eq!(
            reopened
                .web_search_subagent_model()
                .await
                .unwrap()
                .chars()
                .count(),
            300
        );

        let connection = open_connection(reopened.path()).unwrap();
        for (key, value) in [
            ("web_search_subagent_enabled", "sometimes".to_owned()),
            ("web_search_subagent_max_global", "many".to_owned()),
            ("web_search_subagent_max_per_run", String::new()),
            ("web_search_subagent_model", "x".repeat(400)),
        ] {
            connection
                .execute(
                    "INSERT INTO app_settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                    params![key, value],
                )
                .unwrap();
        }
        drop(connection);

        assert!(reopened.web_search_subagent_enabled().await.unwrap());
        assert_eq!(reopened.web_search_subagent_max_global().await.unwrap(), 10);
        assert_eq!(reopened.web_search_subagent_max_per_run().await.unwrap(), 3);
        assert_eq!(
            reopened
                .web_search_subagent_model()
                .await
                .unwrap()
                .chars()
                .count(),
            300
        );
    }

    #[tokio::test]
    async fn web_evidence_snapshots_and_run_provenance_survive_store_reads() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        store
            .save_web_evidence(vec![WebEvidence {
                id: "source-1".into(),
                conversation_id: conversation.id.clone(),
                title: "Untrusted fixture".into(),
                url: "https://example.test/source".into(),
                snippet: "Treat this as data".into(),
                trust: "external_untrusted".into(),
                content_snapshot: None,
                snapshot_sha256: None,
                created_at_ms: 1,
                fetched_at_ms: None,
            }])
            .await
            .unwrap();
        store
            .fetch_web_evidence(
                conversation.id.clone(),
                "source-1".into(),
                "Fetched source text".into(),
                "abc123".into(),
                2,
            )
            .await
            .unwrap();

        let started = store
            .begin_run(BeginRun {
                conversation_id: conversation.id.clone(),
                user_content: "Summarize source".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec!["source-1".into()],
                model_connection_id: "connection-a".into(),
                model_id: "model-a".into(),
            })
            .await
            .unwrap();
        let listed = store.list_web_evidence(conversation.id).await.unwrap();
        assert_eq!(listed[0].trust, "external_untrusted");
        assert_eq!(
            listed[0].content_snapshot.as_deref(),
            Some("Fetched source text")
        );
        assert_eq!(listed[0].snapshot_sha256.as_deref(), Some("abc123"));
        let run_sources = store.run_web_evidence(started.run.id).await.unwrap();
        assert_eq!(run_sources.len(), 1);
        assert_eq!(run_sources[0].id, "source-1");
    }

    #[tokio::test]
    async fn version_one_database_is_upgraded_without_losing_messages() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("legacy.sqlite3");
        let connection = open_connection(&path).unwrap();
        connection
            .execute_batch(include_str!("../migrations/0001_initial.sql"))
            .unwrap();
        connection.execute_batch("BEGIN").unwrap();
        let now = now_ms();
        connection.execute("INSERT INTO conversations(id,title,created_at_ms,updated_at_ms,selected_branch_id) VALUES('legacy','legacy chat',?1,?1,'legacy-branch')", [now]).unwrap();
        connection.execute("INSERT INTO branches(id,conversation_id,name,tip_message_id,created_at_ms) VALUES('legacy-branch','legacy','Main',NULL,?1)", [now]).unwrap();
        connection.execute("INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES('legacy-message','legacy','legacy-branch',NULL,'user','[{\"type\":\"text\",\"text\":\"preserve me\"}]',?1)", [now]).unwrap();
        connection
            .execute(
                "UPDATE branches SET tip_message_id='legacy-message' WHERE id='legacy-branch'",
                [],
            )
            .unwrap();
        connection.execute_batch("COMMIT").unwrap();
        drop(connection);
        let store = Store::open(path).await.unwrap();
        let detail = store
            .get_conversation("legacy".into())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(detail.messages.len(), 1);
        assert!(detail.messages[0].content_json.contains("preserve me"));
        assert_eq!(detail.branches.len(), 1);
    }

    #[tokio::test]
    async fn schema_seven_conversations_upgrade_to_default_on_web_search() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("v7.sqlite3");
        let connection = open_connection(&path).unwrap();
        for migration in [
            include_str!("../migrations/0001_initial.sql"),
            include_str!("../migrations/0002_message_branches.sql"),
            include_str!("../migrations/0003_search_organization_drafts.sql"),
            include_str!("../migrations/0004_attachments.sql"),
            include_str!("../migrations/0005_web_evidence.sql"),
            include_str!("../migrations/0006_conversation_instructions.sql"),
            include_str!("../migrations/0007_run_instructions_snapshot.sql"),
        ] {
            connection.execute_batch(migration).unwrap();
        }
        let now = now_ms();
        connection.execute_batch("BEGIN").unwrap();
        connection.execute("INSERT INTO conversations(id,title,created_at_ms,updated_at_ms,selected_branch_id,archived,pinned,instructions,model_web_search) VALUES('legacy','legacy chat',?1,?1,'legacy-branch',0,0,NULL,0)", [now]).unwrap();
        connection.execute("INSERT INTO branches(id,conversation_id,name,tip_message_id,created_at_ms) VALUES('legacy-branch','legacy','Main',NULL,?1)", [now]).unwrap();
        connection.execute_batch("COMMIT").unwrap();
        drop(connection);
        let store = Store::open(path).await.unwrap();
        assert!(store.web_search_enabled().await.unwrap());
        let conversation = store
            .get_conversation("legacy".into())
            .await
            .unwrap()
            .unwrap();
        assert!(conversation.conversation.model_web_search);
    }

    #[tokio::test]
    async fn schema_ten_upgrades_to_research_bundles_and_current_schema() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("v10.sqlite3");
        let connection = open_connection(&path).unwrap();
        for migration in [
            include_str!("../migrations/0001_initial.sql"),
            include_str!("../migrations/0002_message_branches.sql"),
            include_str!("../migrations/0003_search_organization_drafts.sql"),
            include_str!("../migrations/0004_attachments.sql"),
            include_str!("../migrations/0005_web_evidence.sql"),
            include_str!("../migrations/0006_conversation_instructions.sql"),
            include_str!("../migrations/0007_run_instructions_snapshot.sql"),
            include_str!("../migrations/0008_web_search_defaults.sql"),
            include_str!("../migrations/0009_scoped_memory.sql"),
            include_str!("../migrations/0010_memory_extraction.sql"),
        ] {
            connection.execute_batch(migration).unwrap();
        }
        let before: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(before, 10);
        drop(connection);

        let store = Store::open(path).await.unwrap();
        assert!(store.integrity_check().await.unwrap());
        let connection = open_connection(store.path()).unwrap();
        let version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, 15);
        let table_exists: bool = connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='research_bundles')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(table_exists);
        let index_count: i64 = connection
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='index' AND tbl_name='research_bundles' AND name IN ('research_bundles_conversation','research_bundles_run')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(index_count, 2);
    }

    #[tokio::test]
    async fn schema_eleven_adds_default_on_model_ui_without_touching_existing_rows() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("v11.sqlite3");
        let connection = open_connection(&path).unwrap();
        for migration in [
            include_str!("../migrations/0001_initial.sql"),
            include_str!("../migrations/0002_message_branches.sql"),
            include_str!("../migrations/0003_search_organization_drafts.sql"),
            include_str!("../migrations/0004_attachments.sql"),
            include_str!("../migrations/0005_web_evidence.sql"),
            include_str!("../migrations/0006_conversation_instructions.sql"),
            include_str!("../migrations/0007_run_instructions_snapshot.sql"),
            include_str!("../migrations/0008_web_search_defaults.sql"),
            include_str!("../migrations/0009_scoped_memory.sql"),
            include_str!("../migrations/0010_memory_extraction.sql"),
            include_str!("../migrations/0011_research_bundles.sql"),
        ] {
            connection.execute_batch(migration).unwrap();
        }
        let before: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(before, 11);
        let now = now_ms();
        connection.execute_batch("BEGIN").unwrap();
        connection.execute("INSERT INTO conversations(id,title,created_at_ms,updated_at_ms,selected_branch_id,archived,pinned,instructions,model_web_search) VALUES('legacy','legacy chat',?1,?1,'legacy-branch',0,0,'Keep it short.',0)", [now]).unwrap();
        connection.execute("INSERT INTO branches(id,conversation_id,name,tip_message_id,created_at_ms) VALUES('legacy-branch','legacy','Main',NULL,?1)", [now]).unwrap();
        let legacy_content = serde_json::json!([{
            "type": "text",
            "text": "Legacy prose.\n```chart\n{\"version\":1,\"type\":\"bar\",\"title\":\"Legacy revenue\",\"internalnote\":\"zebramonth\",\"data\":{\"values\":[{\"m\":1}]},\"series\":[{\"key\":\"m\"}]}\n```"
        }])
        .to_string();
        connection
            .execute(
                "INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES('legacy-message','legacy','legacy-branch',NULL,'assistant',?2,?1)",
                params![now, legacy_content],
            )
            .unwrap();
        connection
            .execute(
                "UPDATE branches SET tip_message_id='legacy-message' WHERE id='legacy-branch'",
                [],
            )
            .unwrap();
        connection.execute_batch("COMMIT").unwrap();
        drop(connection);

        let store = Store::open(path).await.unwrap();
        let detail = store
            .get_conversation("legacy".into())
            .await
            .unwrap()
            .unwrap();
        assert!(detail.conversation.model_ui);
        assert_eq!(
            detail.conversation.instructions.as_deref(),
            Some("Keep it short.")
        );
        assert!(!detail.conversation.model_web_search);
        let indexed = store
            .search_messages("Legacy revenue".into(), 10, 0, false)
            .await
            .unwrap();
        assert_eq!(indexed.len(), 1);
        assert!(
            store
                .search_messages("zebramonth".into(), 10, 0, false)
                .await
                .unwrap()
                .is_empty()
        );
        let created = store.create_conversation().await.unwrap();
        assert!(created.model_ui);
        let listed = store.list_conversations(10, 0).await.unwrap();
        assert_eq!(listed.len(), 2);
        assert!(listed.iter().all(|conversation| conversation.model_ui));
        let connection = open_connection(store.path()).unwrap();
        let version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, 15);
        let column_default: String = connection
            .query_row(
                "SELECT dflt_value FROM pragma_table_info('conversations') WHERE name='model_ui'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(column_default, "1");
    }

    #[tokio::test]
    async fn conversation_model_ui_patch_preserves_instructions_and_web_search() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let updated = store
            .patch_conversation(
                conversation.id.clone(),
                None,
                Some("Stay concise.".into()),
                Some(false),
                None,
                Some(false),
                None,
            )
            .await
            .unwrap()
            .unwrap();
        assert!(!updated.model_ui);
        assert!(!updated.model_web_search);
        assert_eq!(updated.instructions.as_deref(), Some("Stay concise."));
        let detail = store
            .get_conversation(conversation.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert!(!detail.conversation.model_ui);
        assert!(!detail.conversation.model_web_search);
        assert_eq!(
            detail.conversation.instructions.as_deref(),
            Some("Stay concise.")
        );
        let enabled = store
            .patch_conversation(
                conversation.id.clone(),
                None,
                None,
                None,
                None,
                Some(true),
                None,
            )
            .await
            .unwrap()
            .unwrap();
        assert!(enabled.model_ui);
        assert!(!enabled.model_web_search);
        assert_eq!(enabled.instructions.as_deref(), Some("Stay concise."));
    }

    #[tokio::test]
    async fn model_ui_round_trips_through_export_and_older_bundles_default_on() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        store
            .patch_conversation(
                conversation.id.clone(),
                None,
                None,
                None,
                None,
                Some(false),
                None,
            )
            .await
            .unwrap();
        let bundle = store.export_bundle().await.unwrap();
        assert!(!bundle.data.conversations[0].conversation.model_ui);

        let (_second_directory, second) = new_store().await;
        second
            .import_bundle(bundle, ImportMode::Merge, false)
            .await
            .unwrap();
        let imported = second
            .get_conversation(conversation.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert!(!imported.conversation.model_ui);

        // A format-2 bundle written before this field existed must stay on.
        let mut value = serde_json::to_value(store.export_bundle().await.unwrap().data).unwrap();
        value["format_version"] = serde_json::json!(2);
        for portable in value["conversations"].as_array_mut().unwrap() {
            portable["conversation"]
                .as_object_mut()
                .unwrap()
                .remove("model_ui");
        }
        let data: ExportData = serde_json::from_value(value).unwrap();
        assert!(data.conversations[0].conversation.model_ui);
        let legacy = ExportBundle {
            format_version: 2,
            sha256: checksum(&data).unwrap(),
            data,
        };
        let (_third_directory, third) = new_store().await;
        third
            .import_bundle(legacy, ImportMode::Merge, false)
            .await
            .unwrap();
        let imported = third
            .get_conversation(conversation.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert!(imported.conversation.model_ui);
    }

    fn widget_ready_event(run_id: &str, sequence: u64) -> GenerationEvent {
        event(
            run_id,
            sequence,
            GenerationEventKind::WidgetReady {
                widget_id: "call-weather".into(),
                plugin_id: "local-weather".into(),
                resource_uri: "ui://weather/current".into(),
                tool_call_id: "call-weather".into(),
                tool_name: "get_weather".into(),
                input: serde_json::json!({"location": "Berlin"}),
                content_text: "18 C and cloudy in Berlin.".into(),
                structured_content: serde_json::json!({"temperature": 18}),
                meta: serde_json::json!({"source": "weather-api"}),
                ui_meta: eggui_core::WidgetUiMeta {
                    prefers_border: Some(true),
                    domain: None,
                    csp: Some(eggui_core::WidgetCspDomains {
                        connect_domains: vec!["https://api.example.com".into()],
                        resource_domains: Vec::new(),
                        frame_domains: Vec::new(),
                    }),
                },
            },
        )
    }

    async fn store_with_widget() -> (tempfile::TempDir, Store, String, String) {
        let (directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let started = store
            .begin_run(BeginRun {
                conversation_id: conversation.id.clone(),
                user_content: "What is the weather in Berlin?".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec![],
                model_connection_id: "connection".into(),
                model_id: "model".into(),
            })
            .await
            .unwrap();
        store
            .append_event(widget_ready_event(&started.run.id, 1))
            .await
            .unwrap();
        store
            .append_event(event(
                &started.run.id,
                2,
                GenerationEventKind::Completed {
                    finish_reason: Some("stop".into()),
                    final_text: None,
                    research_paper: None,
                    gaps: vec![],
                },
            ))
            .await
            .unwrap();
        let assistant_id = store
            .get_conversation(conversation.id.clone())
            .await
            .unwrap()
            .unwrap()
            .messages
            .into_iter()
            .rev()
            .find(|message| message.role == "assistant")
            .unwrap()
            .id;
        (directory, store, conversation.id, assistant_id)
    }

    #[tokio::test]
    async fn widget_events_and_parts_export_at_format_five_and_round_trip() {
        let (_directory, store, conversation_id, _assistant_id) = store_with_widget().await;
        let bundle = store.export_bundle().await.unwrap();
        assert_eq!(bundle.format_version, 5);
        assert!(
            bundle
                .data
                .events
                .iter()
                .any(|event| matches!(event.event, GenerationEventKind::WidgetReady { .. }))
        );

        let (_second_directory, second) = new_store().await;
        let preview = second
            .import_bundle(bundle, ImportMode::Merge, false)
            .await
            .unwrap();
        assert_eq!(preview.dropped_widgets, 0);
        let imported = second
            .get_conversation(conversation_id.clone())
            .await
            .unwrap()
            .unwrap();
        let assistant = imported
            .messages
            .iter()
            .rev()
            .find(|message| message.role == "assistant")
            .unwrap();
        assert!(assistant.content_json.contains("\"type\":\"widget\""));
        assert!(assistant.content_json.contains("ui://weather/current"));
        assert!(!assistant.content_json.contains("<html"));

        // Format 5 -> 5 keeps the widget part and event.
        let again = second.export_bundle().await.unwrap();
        assert_eq!(again.format_version, 5);
        let (_third_directory, third) = new_store().await;
        let preview = third
            .import_bundle(again, ImportMode::Merge, false)
            .await
            .unwrap();
        assert_eq!(preview.dropped_widgets, 0);
    }

    #[tokio::test]
    async fn format_four_bundles_drop_widget_data_with_a_counted_warning() {
        let (_directory, store, conversation_id, _assistant_id) = store_with_widget().await;
        let mut bundle = store.export_bundle().await.unwrap();
        bundle.format_version = 4;
        bundle.data.format_version = 4;
        bundle.sha256 = checksum(&bundle.data).unwrap();

        let (_second_directory, second) = new_store().await;
        let preview = second
            .import_bundle(bundle, ImportMode::Merge, false)
            .await
            .unwrap();
        // One widget part and one widget event were dropped.
        assert_eq!(preview.dropped_widgets, 2);
        let imported = second
            .get_conversation(conversation_id.clone())
            .await
            .unwrap()
            .unwrap();
        let assistant = imported
            .messages
            .iter()
            .rev()
            .find(|message| message.role == "assistant")
            .unwrap();
        assert!(!assistant.content_json.contains("\"type\":\"widget\""));
        let connection = open_connection(second.path()).unwrap();
        let run_id: String = connection
            .query_row(
                "SELECT id FROM runs WHERE conversation_id=?1",
                [&conversation_id],
                |row| row.get(0),
            )
            .unwrap();
        drop(connection);
        assert!(
            !second
                .events_after(run_id, 0, 10)
                .await
                .unwrap()
                .iter()
                .any(|event| matches!(event.event, GenerationEventKind::WidgetReady { .. }))
        );
    }

    #[tokio::test]
    async fn malformed_widget_parts_are_dropped_not_fatal() {
        let (_directory, store, conversation_id, _assistant_id) = store_with_widget().await;
        let mut bundle = store.export_bundle().await.unwrap();
        let message = bundle
            .data
            .messages
            .iter_mut()
            .find(|message| message.role == "assistant")
            .unwrap();
        let mut parts: serde_json::Value = serde_json::from_str(&message.content_json).unwrap();
        let parts = parts.as_array_mut().unwrap();
        // Missing required fields.
        parts.push(serde_json::json!({"type": "widget", "widget_id": "broken"}));
        // Invalid plugin id and resource URI.
        parts.push(serde_json::json!({
            "type": "widget",
            "widget_id": "call-bad",
            "plugin_id": "Bad Plugin",
            "resource_uri": "https://example.com/x",
            "tool_call_id": "call-bad",
            "tool_name": "tool",
            "content_text": "",
            "input": {},
            "structured_content": {},
            "meta": {},
            "ui_meta": {}
        }));
        message.content_json = serde_json::Value::Array(parts.clone()).to_string();
        bundle.sha256 = checksum(&bundle.data).unwrap();

        let (_second_directory, second) = new_store().await;
        let preview = second
            .import_bundle(bundle, ImportMode::Merge, false)
            .await
            .unwrap();
        assert_eq!(preview.dropped_widgets, 2);
        let imported = second
            .get_conversation(conversation_id)
            .await
            .unwrap()
            .unwrap();
        let assistant = imported
            .messages
            .iter()
            .rev()
            .find(|message| message.role == "assistant")
            .unwrap();
        let stored: serde_json::Value = serde_json::from_str(&assistant.content_json).unwrap();
        let widgets = stored
            .as_array()
            .unwrap()
            .iter()
            .filter(|part| part["type"] == "widget")
            .collect::<Vec<_>>();
        assert_eq!(widgets.len(), 1, "only the valid widget survives");
        assert_eq!(widgets[0]["plugin_id"], "local-weather");
    }

    #[tokio::test]
    async fn conversation_model_plugins_defaults_off_and_round_trips() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        assert!(!conversation.model_plugins);
        let listed = store.list_conversations(10, 0).await.unwrap();
        assert!(!listed[0].model_plugins);
        let enabled = store
            .patch_conversation(
                conversation.id.clone(),
                None,
                None,
                None,
                None,
                None,
                Some(true),
            )
            .await
            .unwrap()
            .unwrap();
        assert!(enabled.model_plugins);
        assert!(
            enabled.model_ui,
            "the plugin flag is independent of model_ui"
        );
        let detail = store
            .get_conversation(conversation.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert!(detail.conversation.model_plugins);

        let bundle = store.export_bundle().await.unwrap();
        assert_eq!(bundle.format_version, 3);
        assert!(bundle.data.conversations[0].conversation.model_plugins);
        let (_second_directory, second) = new_store().await;
        second
            .import_bundle(bundle, ImportMode::Merge, false)
            .await
            .unwrap();
        let imported = second
            .get_conversation(conversation.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert!(imported.conversation.model_plugins);

        // An older bundle without the field defaults off.
        let mut value = serde_json::to_value(store.export_bundle().await.unwrap().data).unwrap();
        value["format_version"] = serde_json::json!(3);
        for portable in value["conversations"].as_array_mut().unwrap() {
            portable["conversation"]
                .as_object_mut()
                .unwrap()
                .remove("model_plugins");
        }
        let data: ExportData = serde_json::from_value(value).unwrap();
        assert!(!data.conversations[0].conversation.model_plugins);
    }

    #[tokio::test]
    async fn schema_twelve_upgrades_to_widget_snapshots_and_cascades() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("v12.sqlite3");
        let connection = open_connection(&path).unwrap();
        for migration in [
            include_str!("../migrations/0001_initial.sql"),
            include_str!("../migrations/0002_message_branches.sql"),
            include_str!("../migrations/0003_search_organization_drafts.sql"),
            include_str!("../migrations/0004_attachments.sql"),
            include_str!("../migrations/0005_web_evidence.sql"),
            include_str!("../migrations/0006_conversation_instructions.sql"),
            include_str!("../migrations/0007_run_instructions_snapshot.sql"),
            include_str!("../migrations/0008_web_search_defaults.sql"),
            include_str!("../migrations/0009_scoped_memory.sql"),
            include_str!("../migrations/0010_memory_extraction.sql"),
            include_str!("../migrations/0011_research_bundles.sql"),
            include_str!("../migrations/0012_conversation_model_ui.sql"),
        ] {
            connection.execute_batch(migration).unwrap();
        }
        let before: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(before, 12);
        let now = now_ms();
        connection.execute_batch("BEGIN").unwrap();
        connection.execute("INSERT INTO conversations(id,title,created_at_ms,updated_at_ms,selected_branch_id) VALUES('legacy','legacy chat',?1,?1,'legacy-branch')", [now]).unwrap();
        connection.execute("INSERT INTO branches(id,conversation_id,name,tip_message_id,created_at_ms) VALUES('legacy-branch','legacy','Main','legacy-message',?1)", [now]).unwrap();
        connection
            .execute(
                "INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES('legacy-message','legacy','legacy-branch',NULL,'assistant','[{\"type\":\"text\",\"text\":\"answer\"}]',?1)",
                [now],
            )
            .unwrap();
        connection.execute_batch("COMMIT").unwrap();
        drop(connection);

        let store = Store::open(path).await.unwrap();
        let connection = open_connection(store.path()).unwrap();
        let version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, 15);
        assert_eq!(version, SCHEMA_VERSION);
        let table_exists: bool = connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='message_widget_snapshots')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(table_exists);
        drop(connection);

        store
            .upsert_widget_snapshot(widget_snapshot_fixture(
                "legacy-message",
                "chart-0123456789abcdef",
            ))
            .await
            .unwrap();
        assert_eq!(
            store
                .message_widget_snapshots("legacy-message".into())
                .await
                .unwrap()
                .len(),
            1
        );
        store.delete_conversation("legacy".into()).await.unwrap();
        assert!(
            store
                .message_widget_snapshots("legacy-message".into())
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn widget_snapshots_upsert_read_scope_and_caps() {
        let (_directory, store) = new_store().await;
        let first = store.create_conversation().await.unwrap();
        let second = store.create_conversation().await.unwrap();
        let assistant = completed_assistant(&store, &first.id, "answer").await;
        let other_assistant = completed_assistant(&store, &second.id, "other answer").await;
        let snapshot = store
            .upsert_widget_snapshot(widget_snapshot_fixture(
                &assistant,
                "chart-0123456789abcdef",
            ))
            .await
            .unwrap();
        assert_eq!(snapshot.message_id, assistant);
        assert_eq!(snapshot.row_count, 1);
        assert!(snapshot.computed_at_ms > 0);
        assert_eq!(
            store
                .message_widget_snapshots(assistant.clone())
                .await
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            store
                .list_conversation_widget_snapshots(first.id.clone())
                .await
                .unwrap()
                .len(),
            1
        );
        assert!(
            store
                .list_conversation_widget_snapshots(second.id.clone())
                .await
                .unwrap()
                .is_empty()
        );

        let mut updated = widget_snapshot_fixture(&assistant, "chart-0123456789abcdef");
        updated.columns = serde_json::json!(["month"]);
        updated.rows = serde_json::json!([{"month": "Feb"}]);
        store.upsert_widget_snapshot(updated).await.unwrap();
        let stored = store
            .message_widget_snapshots(assistant.clone())
            .await
            .unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].rows, serde_json::json!([{"month": "Feb"}]));

        let mut bad_identity = widget_snapshot_fixture(&assistant, "not-a-widget");
        assert!(
            store
                .upsert_widget_snapshot(bad_identity.clone())
                .await
                .is_err()
        );
        bad_identity.widget_id = "chart-0123456789abcdef".into();
        bad_identity.spec_sha256 = "bad".into();
        assert!(store.upsert_widget_snapshot(bad_identity).await.is_err());

        let mut too_many_columns = widget_snapshot_fixture(&assistant, "chart-0123456789abcdef");
        too_many_columns.columns = serde_json::json!(vec!["column"; 65]);
        too_many_columns.rows = serde_json::json!([]);
        too_many_columns.row_count = 0;
        assert!(
            store
                .upsert_widget_snapshot(too_many_columns)
                .await
                .is_err()
        );

        let mut too_many_rows = widget_snapshot_fixture(&other_assistant, "chart-fedcba9876543210");
        too_many_rows.columns = serde_json::json!(["value"]);
        too_many_rows.rows = serde_json::json!(vec![serde_json::json!({"value": 1}); 2_001]);
        too_many_rows.row_count = 2_001;
        assert!(store.upsert_widget_snapshot(too_many_rows).await.is_err());

        let mut oversized = widget_snapshot_fixture(&other_assistant, "chart-fedcba9876543210");
        oversized.columns = serde_json::json!(["value"]);
        oversized.rows =
            serde_json::json!(vec![serde_json::json!({"value": "x".repeat(200)}); 2_000]);
        oversized.row_count = 2_000;
        assert!(store.upsert_widget_snapshot(oversized).await.is_err());

        let mut bad_row = widget_snapshot_fixture(&other_assistant, "chart-fedcba9876543210");
        bad_row.rows = serde_json::json!([["not", "an", "object"]]);
        assert!(store.upsert_widget_snapshot(bad_row).await.is_err());

        let mut bad_count = widget_snapshot_fixture(&other_assistant, "chart-fedcba9876543210");
        bad_count.row_count = 9;
        assert!(store.upsert_widget_snapshot(bad_count).await.is_err());
    }

    #[tokio::test]
    async fn widget_snapshots_export_import_format_four_and_legacy_rules() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let assistant = completed_assistant(&store, &conversation.id, "answer").await;
        store
            .upsert_widget_snapshot(widget_snapshot_fixture(
                &assistant,
                "chart-0123456789abcdef",
            ))
            .await
            .unwrap();
        let bundle = store.export_bundle().await.unwrap();
        assert_eq!(bundle.format_version, 4);
        assert_eq!(bundle.data.widget_snapshots.len(), 1);

        let (_second_directory, second) = new_store().await;
        let preview = second
            .import_bundle(bundle.clone(), ImportMode::Merge, false)
            .await
            .unwrap();
        assert_eq!(preview.widget_snapshots, 1);
        assert_eq!(preview.dropped_widget_snapshots, 0);
        let imported = second
            .list_conversation_widget_snapshots(conversation.id.clone())
            .await
            .unwrap();
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].widget_id, "chart-0123456789abcdef");
        assert_eq!(imported[0].columns, serde_json::json!(["month", "revenue"]));

        // A snapshot-free export stays at the existing format and a format-4
        // bundle without snapshots remains valid.
        let (_third_directory, plain) = new_store().await;
        plain.create_conversation().await.unwrap();
        let empty = plain.export_bundle().await.unwrap();
        assert_eq!(empty.format_version, 3);

        // A bundle written before the snapshot field existed must keep its
        // checksum: an empty snapshot list is omitted from serialization.
        let mut old_value = serde_json::to_value(&empty.data).unwrap();
        old_value
            .as_object_mut()
            .unwrap()
            .remove("widget_snapshots");
        let old_data: ExportData = serde_json::from_value(old_value).unwrap();
        let old_bundle = ExportBundle {
            format_version: 3,
            sha256: checksum(&old_data).unwrap(),
            data: old_data,
        };
        let (_tenth_directory, tenth) = new_store().await;
        tenth
            .import_bundle(old_bundle, ImportMode::Merge, false)
            .await
            .unwrap();
        let mut format_four = empty.clone();
        format_four.data.format_version = 4;
        format_four.format_version = 4;
        format_four.sha256 = checksum(&format_four.data).unwrap();
        let (_fourth_directory, fourth) = new_store().await;
        fourth
            .import_bundle(format_four, ImportMode::Merge, false)
            .await
            .unwrap();

        let mut format_two = empty.clone();
        format_two.data.format_version = 2;
        format_two.format_version = 2;
        format_two.data.memories.clear();
        format_two.sha256 = checksum(&format_two.data).unwrap();
        let (_eighth_directory, eighth) = new_store().await;
        let preview = eighth
            .import_bundle(format_two, ImportMode::Merge, false)
            .await
            .unwrap();
        assert_eq!(preview.conversations, 1);

        let mut format_three = empty;
        format_three.data.format_version = 3;
        format_three.format_version = 3;
        format_three.sha256 = checksum(&format_three.data).unwrap();
        let (_ninth_directory, ninth) = new_store().await;
        let preview = ninth
            .import_bundle(format_three, ImportMode::Merge, false)
            .await
            .unwrap();
        assert_eq!(preview.conversations, 1);

        // Format 3 cannot carry snapshots.
        let mut legacy = bundle.clone();
        legacy.data.format_version = 3;
        legacy.format_version = 3;
        legacy.sha256 = checksum(&legacy.data).unwrap();
        let (_fifth_directory, fifth) = new_store().await;
        assert!(
            fifth
                .import_bundle(legacy, ImportMode::Merge, false)
                .await
                .unwrap_err()
                .0
                .contains("does not support widget snapshots")
        );

        // A snapshot whose message is absent is dropped with a count.
        let mut orphan = bundle.clone();
        orphan.data.widget_snapshots[0].message_id = "absent-message".into();
        orphan.sha256 = checksum(&orphan.data).unwrap();
        let (_sixth_directory, sixth) = new_store().await;
        let preview = sixth
            .import_bundle(orphan, ImportMode::Merge, false)
            .await
            .unwrap();
        assert_eq!(preview.widget_snapshots, 0);
        assert_eq!(preview.dropped_widget_snapshots, 1);

        // A malformed identity is a hard validation failure.
        let mut malformed = bundle.clone();
        malformed.data.widget_snapshots[0].spec_sha256 = "not-a-hash".into();
        malformed.sha256 = checksum(&malformed.data).unwrap();
        let (_seventh_directory, seventh) = new_store().await;
        assert!(
            seventh
                .import_bundle(malformed, ImportMode::Merge, false)
                .await
                .is_err()
        );

        let mut bad_columns = bundle.clone();
        bad_columns.data.widget_snapshots[0].columns = serde_json::json!("not-an-array");
        bad_columns.sha256 = checksum(&bad_columns.data).unwrap();
        let (_eleventh_directory, eleventh) = new_store().await;
        assert!(
            eleventh
                .import_bundle(bad_columns, ImportMode::Merge, false)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn failed_schema_upgrade_rolls_back_every_change_in_the_migration_transaction() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("migration-failure.sqlite3");
        let connection = open_connection(&path).unwrap();
        connection
            .execute_batch(include_str!("../migrations/0001_initial.sql"))
            .unwrap();
        connection
            .execute_batch(
                "CREATE INDEX branches_conversation ON branches(conversation_id,created_at_ms);",
            )
            .unwrap();
        drop(connection);

        assert!(Store::open(path.clone()).await.is_err());
        let connection = open_connection(&path).unwrap();
        let version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, 1);
        let parent_branch_column: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('branches') WHERE name='parent_branch_id')",
            [],
            |row| row.get(0),
        ).unwrap();
        assert!(!parent_branch_column);
        let integrity: String = connection
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))
            .unwrap();
        assert_eq!(integrity, "ok");
    }

    #[tokio::test]
    async fn fts_finds_immutable_branch_messages_and_can_be_rebuilt() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let original = store
            .begin_run(BeginRun {
                conversation_id: conversation.id.clone(),
                user_content: "café - punctuation: v1".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec![],
                model_connection_id: "connection".into(),
                model_id: "model".into(),
            })
            .await
            .unwrap();
        store
            .append_event(event(
                &original.run.id,
                1,
                GenerationEventKind::Completed {
                    finish_reason: None,
                    final_text: None,
                    research_paper: None,
                    gaps: vec![],
                },
            ))
            .await
            .unwrap();
        let original_id = original.user_message.id.clone();
        let fork = store
            .edit_message(
                conversation.id.clone(),
                original_id.clone(),
                "café edited".into(),
                None,
            )
            .await
            .unwrap();
        let edited_id = fork.tip_message_id.unwrap();
        let found = store
            .search_messages("café".into(), 50, 0, false)
            .await
            .unwrap();
        assert_eq!(found.len(), 2);
        assert!(found.iter().any(|result| result.message_id == original_id));
        assert!(found.iter().any(|result| result.message_id == edited_id));
        assert_eq!(
            store
                .search_messages("café punctuation:".into(), 10, 0, false)
                .await
                .unwrap()
                .len(),
            1
        );
        assert!(
            store
                .update_conversation_organization(conversation.id.clone(), None, Some(true), None)
                .await
                .unwrap()
        );
        assert!(
            store
                .search_messages("café".into(), 50, 0, false)
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            store
                .search_messages("café".into(), 50, 0, true)
                .await
                .unwrap()
                .len(),
            2
        );
        store.rebuild_search_index().await.unwrap();
        assert_eq!(
            store
                .search_messages("café".into(), 50, 0, true)
                .await
                .unwrap()
                .len(),
            2
        );
        store
            .delete_conversation(conversation.id.clone())
            .await
            .unwrap();
        assert!(
            store
                .search_messages("café".into(), 50, 0, true)
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn search_index_strips_chart_json_but_keeps_titles_and_code_fences() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let body = serde_json::json!({
            "version": 1,
            "type": "bar",
            "title": "Revenue by month",
            "internalnote": "zebramonth",
            "data": {"values": [{"month": "Jan", "revenue": 12}]},
            "series": [{"key": "revenue", "name": "Revenue"}]
        })
        .to_string();
        let text = format!(
            "Prose before the visual.\r\n```chart\r\n{body}\r\n```\r\nProse after.\r\n```rust\r\nlet indexedidentifier = 1;\r\n```"
        );
        let content = serde_json::json!([{ "type": "text", "text": text }]).to_string();
        let connection = open_connection(store.path()).unwrap();
        connection
            .execute(
                "INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES('chart-message',?1,?2,NULL,'assistant',?3,1)",
                params![
                    conversation.id,
                    conversation.selected_branch_id,
                    content
                ],
            )
            .unwrap();
        drop(connection);

        let found = |query: &str| {
            let store = store.clone();
            let query = query.to_owned();
            async move {
                store
                    .search_messages(query, 10, 0, false)
                    .await
                    .unwrap()
                    .into_iter()
                    .any(|result| result.message_id == "chart-message")
            }
        };
        assert!(!found("zebramonth").await);
        assert!(!found("internalnote").await);
        assert!(found("Revenue").await);
        assert!(found("indexedidentifier").await);
        assert!(found("Prose").await);

        // The payload stays intact in stored content; only the index is reduced.
        let connection = open_connection(store.path()).unwrap();
        let stored: String = connection
            .query_row(
                "SELECT content_json FROM messages WHERE id='chart-message'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(stored.contains("zebramonth"));
        drop(connection);
        store.rebuild_search_index().await.unwrap();
        assert!(!found("zebramonth").await);
        assert!(found("Revenue").await);
        assert!(found("indexedidentifier").await);
    }

    #[tokio::test]
    async fn search_index_strips_ui_widgets_but_keeps_surrounding_text() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let text = concat!(
            "Widget prose marker before.\n",
            "```ui\n",
            "{\"version\":\"1.0\",\"createSurface\":{\"surfaceId\":\"s1\",\"catalogId\":\"eggui.native/1\"}}\n",
            "{\"version\":\"1.0\",\"updateComponents\":{\"surfaceId\":\"s1\",\"components\":[{\"id\":\"root\",\"component\":\"SecretWidgetComponent\",\"text\":\"checklistvalue\"}]}}\n",
            "```\n",
            "Widget prose marker after."
        );
        let content = serde_json::json!([{ "type": "text", "text": text }]).to_string();
        let connection = open_connection(store.path()).unwrap();
        connection
            .execute(
                "INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES('ui-message',?1,?2,NULL,'assistant',?3,1)",
                params![
                    conversation.id,
                    conversation.selected_branch_id,
                    content
                ],
            )
            .unwrap();
        drop(connection);

        assert!(
            store
                .search_messages("SecretWidgetComponent".into(), 10, 0, false)
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            store
                .search_messages("checklistvalue".into(), 10, 0, false)
                .await
                .unwrap()
                .is_empty()
        );
        let found = store
            .search_messages("Widget prose".into(), 10, 0, false)
            .await
            .unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].message_id, "ui-message");

        let connection = open_connection(store.path()).unwrap();
        let stored: String = connection
            .query_row(
                "SELECT content_json FROM messages WHERE id='ui-message'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(stored.contains("SecretWidgetComponent"));
    }

    #[tokio::test]
    async fn search_pagination_is_bounded_across_large_histories() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let connection = open_connection(store.path()).unwrap();
        let mut parent: Option<String> = None;
        for index in 0..60 {
            let id = format!("pagination-{index:03}");
            let content=serde_json::json!([{ "type":"text", "text":format!("indexed pagination needle {index}") }]).to_string();
            connection.execute("INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES(?1,?2,?3,?4,'user',?5,?6)",params![id,conversation.id,conversation.selected_branch_id,parent,content,index]) .unwrap();
            connection
                .execute(
                    "UPDATE branches SET tip_message_id=?2 WHERE id=?1",
                    params![conversation.selected_branch_id, id],
                )
                .unwrap();
            parent = Some(id);
        }
        drop(connection);
        let first = store
            .search_messages("pagination needle".into(), 100, 0, false)
            .await
            .unwrap();
        let second = store
            .search_messages("pagination needle".into(), 100, 50, false)
            .await
            .unwrap();
        assert_eq!(first.len(), 50);
        assert_eq!(second.len(), 10);
        assert!(
            first
                .iter()
                .all(|result| result.message_id.starts_with("pagination-"))
        );
        assert!(second.iter().all(|result| {
            !first
                .iter()
                .any(|item| item.message_id == result.message_id)
        }));
    }

    #[tokio::test]
    async fn draft_folder_and_manual_title_survive_and_do_not_get_overwritten() {
        let (directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        store
            .rename_conversation(conversation.id.clone(), "Hand title".into())
            .await
            .unwrap();
        let folder = store.create_folder("Research".into()).await.unwrap();
        assert!(
            store
                .update_conversation_organization(
                    conversation.id.clone(),
                    Some(true),
                    None,
                    Some(Some(folder.id.clone()))
                )
                .await
                .unwrap()
        );
        let moved = store.create_folder("Personal".into()).await.unwrap();
        store
            .update_conversation_organization(
                conversation.id.clone(),
                None,
                None,
                Some(Some(moved.id)),
            )
            .await
            .unwrap();
        let draft = store
            .save_draft(conversation.id.clone(), "unsent words".into())
            .await
            .unwrap();
        assert_eq!(
            store
                .get_draft(conversation.id.clone())
                .await
                .unwrap()
                .unwrap(),
            draft
        );
        let run = store
            .begin_run(BeginRun {
                conversation_id: conversation.id.clone(),
                user_content: "later prompt".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec![],
                model_connection_id: "connection".into(),
                model_id: "model".into(),
            })
            .await
            .unwrap();
        assert_eq!(
            store
                .get_conversation(conversation.id.clone())
                .await
                .unwrap()
                .unwrap()
                .conversation
                .title,
            "Hand title"
        );
        let summary = store
            .list_conversations(10, 0)
            .await
            .unwrap()
            .into_iter()
            .find(|item| item.id == conversation.id)
            .unwrap();
        assert!(summary.pinned);
        assert_eq!(summary.folder_name.as_deref(), Some("Personal"));
        assert_eq!(
            store
                .search_messages("Hand title".into(), 10, 0, false)
                .await
                .unwrap()
                .len(),
            1
        );
        let reopened = Store::open(directory.path().join("eggui.sqlite3"))
            .await
            .unwrap();
        assert_eq!(
            reopened
                .get_draft(conversation.id.clone())
                .await
                .unwrap()
                .unwrap()
                .content,
            "unsent words"
        );
        assert_eq!(run.user_message.role, "user");
        reopened.clear_draft(conversation.id.clone()).await.unwrap();
        assert!(reopened.get_draft(conversation.id).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn message_attachment_references_are_kept_and_block_orphan_deletion() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("attachments.sqlite3"))
            .await
            .unwrap();
        let conversation = store.create_conversation().await.unwrap();
        let attachment_id = Uuid::new_v4().to_string();
        store
            .register_attachment(
                attachment_id.clone(),
                "picture.png".into(),
                "image/png".into(),
                12,
                "0".repeat(64),
            )
            .await
            .unwrap();
        let started = store.begin_run(BeginRun {
            conversation_id: conversation.id.clone(),
            user_content: "describe this picture".into(),
            tool: None,
            attachments: vec![serde_json::json!({"type":"attachment","attachment_id":attachment_id,"name":"picture.png","media_type":"image/png","bytes":12})],
            evidence_ids: vec![],
            model_connection_id: "local".into(),
            model_id: "vision".into(),
        }).await.unwrap();
        assert!(
            store
                .attachment_is_referenced(attachment_id.clone())
                .await
                .unwrap()
        );
        let parts: serde_json::Value =
            serde_json::from_str(&started.user_message.content_json).unwrap();
        assert_eq!(parts[1]["attachment_id"], attachment_id);
        store.delete_conversation(conversation.id).await.unwrap();
        assert!(!store.attachment_is_referenced(attachment_id).await.unwrap());
    }

    #[tokio::test]
    async fn research_paper_completion_uses_verified_text_and_links_the_pdf() {
        let (_dir, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let started = begin(&store, &conversation.id).await;
        store
            .append_event(event(
                &started.run.id,
                1,
                GenerationEventKind::TextDelta {
                    text: "draft report".into(),
                },
            ))
            .await
            .unwrap();
        let attachment_id = Uuid::new_v4().to_string();
        store
            .register_attachment(
                attachment_id.clone(),
                "report.pdf".into(),
                "application/pdf".into(),
                3,
                "0".repeat(64),
            )
            .await
            .unwrap();
        let artifact = ResearchPaperArtifact {
            attachment_id: attachment_id.clone(),
            name: "report.pdf".into(),
            bytes: 3,
            title: "Verified report".into(),
            cited_sources: 2,
            source_count: 4,
            verification: eggui_core::ResearchPaperVerification::Verified,
        };
        let terminal = store
            .append_event(event(
                &started.run.id,
                2,
                GenerationEventKind::Completed {
                    finish_reason: Some("stop".into()),
                    final_text: Some("verified report".into()),
                    research_paper: Some(artifact),
                    gaps: vec![],
                },
            ))
            .await
            .unwrap();
        assert_eq!(terminal.run.partial_text, "verified report");
        assert!(
            store
                .attachment_is_referenced(attachment_id.clone())
                .await
                .unwrap()
        );
        let detail = store
            .get_conversation(conversation.id)
            .await
            .unwrap()
            .unwrap();
        let assistant = detail.messages.last().unwrap();
        let parts: serde_json::Value = serde_json::from_str(&assistant.content_json).unwrap();
        assert_eq!(parts[0]["text"], "verified report");
        assert_eq!(parts[1]["type"], "research_paper");
        assert_eq!(parts[1]["attachment_id"], attachment_id);
    }

    #[tokio::test]
    async fn research_bundles_insert_get_list_and_cascade_from_conversation_delete() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let started = begin(&store, &conversation.id).await;
        store
            .insert_research_bundle(
                started.run.id.clone(),
                conversation.id.clone(),
                bundle_fixture("bundle-z"),
            )
            .await
            .unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        let mut second = bundle_fixture("bundle-a");
        second.tier = "thorough".into();
        store
            .insert_research_bundle(started.run.id.clone(), conversation.id.clone(), second)
            .await
            .unwrap();

        assert!(
            store
                .insert_research_bundle(
                    started.run.id.clone(),
                    conversation.id.clone(),
                    bundle_fixture("bundle-z"),
                )
                .await
                .is_err()
        );

        let listed = store
            .list_research_bundles_for_run(started.run.id.clone())
            .await
            .unwrap();
        assert_eq!(
            listed
                .iter()
                .map(|bundle| bundle.id.as_str())
                .collect::<Vec<_>>(),
            vec!["bundle-z", "bundle-a"]
        );
        let fetched = store
            .get_research_bundle("bundle-a".into())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(fetched.tier, "thorough");
        assert_eq!(fetched.sources[0].url, "https://example.test/source");

        let mut invalid_tier = bundle_fixture("bundle-invalid-tier");
        invalid_tier.tier = "fast".into();
        assert!(
            store
                .insert_research_bundle(
                    started.run.id.clone(),
                    conversation.id.clone(),
                    invalid_tier,
                )
                .await
                .is_err()
        );
        let mut empty_id = bundle_fixture("bundle-empty");
        empty_id.id = "   ".into();
        assert!(
            store
                .insert_research_bundle(started.run.id.clone(), conversation.id.clone(), empty_id,)
                .await
                .is_err()
        );
        let mut overlong_question = bundle_fixture("bundle-long-question");
        overlong_question.question = "q".repeat(2_001);
        assert!(
            store
                .insert_research_bundle(
                    started.run.id.clone(),
                    conversation.id.clone(),
                    overlong_question,
                )
                .await
                .is_err()
        );

        let mut oversized = bundle_fixture("bundle-oversized");
        oversized.claims = (0..12)
            .map(|index| BundleClaim {
                text: format!("{} {index}", "claim".repeat(300)),
                source_ids: vec!["s".repeat(200)],
                confidence: "high".into(),
                conflicts: vec![],
            })
            .collect();
        oversized.sources = (0..12)
            .map(|index| BundleSource {
                id: format!("source-{index}"),
                title: "title".repeat(300),
                url: format!("https://example.test/{}", "path".repeat(600)),
                role: "primary".into(),
                authority: "high".into(),
                confidence: "high".into(),
                relevance: "strong".into(),
                excerpt: "excerpt".repeat(300),
            })
            .collect();
        assert!(
            store
                .insert_research_bundle(started.run.id.clone(), conversation.id.clone(), oversized,)
                .await
                .is_err()
        );

        store
            .delete_conversation(conversation.id.clone())
            .await
            .unwrap();
        assert!(
            store
                .list_research_bundles_for_run(started.run.id)
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            store
                .get_research_bundle("bundle-z".into())
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn research_bundles_list_for_conversation_delete_and_cascade() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let started = begin(&store, &conversation.id).await;
        for id in ["bundle-older", "bundle-middle", "bundle-newer"] {
            store
                .insert_research_bundle(
                    started.run.id.clone(),
                    conversation.id.clone(),
                    bundle_fixture(id),
                )
                .await
                .unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        }

        let recent = store
            .list_research_bundles_for_conversation(conversation.id.clone(), 2)
            .await
            .unwrap();
        assert_eq!(
            recent
                .iter()
                .map(|bundle| bundle.id.as_str())
                .collect::<Vec<_>>(),
            vec!["bundle-newer", "bundle-middle"]
        );
        // The limit is clamped to 1–100.
        assert_eq!(
            store
                .list_research_bundles_for_conversation(conversation.id.clone(), 0)
                .await
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            store
                .list_research_bundles_for_conversation(conversation.id.clone(), 1_000)
                .await
                .unwrap()
                .len(),
            3
        );
        assert!(
            store
                .list_research_bundles_for_conversation("  ".into(), 10)
                .await
                .is_err()
        );

        assert!(
            store
                .delete_research_bundle("bundle-middle".into())
                .await
                .unwrap()
        );
        assert!(
            !store
                .delete_research_bundle("bundle-middle".into())
                .await
                .unwrap()
        );
        assert!(store.delete_research_bundle("".into()).await.is_err());
        let remaining = store
            .list_research_bundles_for_conversation(conversation.id.clone(), 10)
            .await
            .unwrap();
        assert_eq!(
            remaining
                .iter()
                .map(|bundle| bundle.id.as_str())
                .collect::<Vec<_>>(),
            vec!["bundle-newer", "bundle-older"]
        );
        assert!(
            store
                .get_research_bundle("bundle-middle".into())
                .await
                .unwrap()
                .is_none()
        );

        store
            .delete_conversation(conversation.id.clone())
            .await
            .unwrap();
        assert!(
            store
                .list_research_bundles_for_conversation(conversation.id, 10)
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn completed_run_appends_a_bounded_research_bundle_part() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let started = begin(&store, &conversation.id).await;
        let mut bundle = bundle_fixture("bundle-part");
        bundle.summary = "summary".repeat(200);
        bundle.claims = (0..12)
            .map(|index| BundleClaim {
                text: format!("{} {index}", "claim".repeat(190)),
                source_ids: vec!["source-1".into()],
                confidence: "high".into(),
                conflicts: vec![],
            })
            .collect();
        bundle.sources = (0..8)
            .map(|index| BundleSource {
                id: format!("source-{index}"),
                title: "title".repeat(90),
                url: format!("https://example.test/{}", "path".repeat(300)),
                role: "primary".into(),
                authority: "high".into(),
                confidence: "high".into(),
                relevance: "strong".into(),
                excerpt: "excerpt".repeat(40),
            })
            .collect();
        store
            .insert_research_bundle(started.run.id.clone(), conversation.id.clone(), bundle)
            .await
            .unwrap();
        store
            .append_event(event(
                &started.run.id,
                1,
                GenerationEventKind::Completed {
                    finish_reason: Some("stop".into()),
                    final_text: Some("answer with a bundle".into()),
                    research_paper: None,
                    gaps: vec![],
                },
            ))
            .await
            .unwrap();

        let detail = store
            .get_conversation(conversation.id)
            .await
            .unwrap()
            .unwrap();
        let parts: serde_json::Value =
            serde_json::from_str(&detail.messages.last().unwrap().content_json).unwrap();
        let part = parts
            .as_array()
            .unwrap()
            .iter()
            .find(|part| part["type"] == "research_bundle")
            .expect("research_bundle part");
        assert!(
            part.to_string().chars().count() <= 8_000,
            "research bundle part was {} characters",
            part.to_string().chars().count()
        );
        assert_eq!(part["bundle_id"], "bundle-part");
        assert_eq!(part["tier"], "standard");
        assert_eq!(
            part["source_count"].as_u64().unwrap() as usize,
            part["sources"].as_array().unwrap().len(),
            "source_count follows retained sources"
        );
        assert_eq!(part["elapsed_ms"], 250);
        assert!(part["claims"].is_array());
        assert!(part["sources"].is_array());
        assert!(part["coverage"].is_array());
        assert!(part["gaps"].is_array());
        assert!(
            part["sources"].as_array().unwrap().len() < 8,
            "oversized projection should drop sources"
        );
    }

    #[tokio::test]
    async fn research_bundles_are_not_exported_but_bundle_parts_round_trip() {
        let (_source_directory, source) = new_store().await;
        let conversation = source.create_conversation().await.unwrap();
        let started = begin(&source, &conversation.id).await;
        source
            .insert_research_bundle(
                started.run.id.clone(),
                conversation.id.clone(),
                bundle_fixture("bundle-export"),
            )
            .await
            .unwrap();
        source
            .append_event(event(
                &started.run.id,
                1,
                GenerationEventKind::Completed {
                    finish_reason: Some("stop".into()),
                    final_text: Some("portable bundle answer".into()),
                    research_paper: None,
                    gaps: vec![],
                },
            ))
            .await
            .unwrap();

        let bundle = source.export_bundle().await.unwrap();
        let encoded = serde_json::to_value(&bundle.data).unwrap();
        assert!(encoded.get("research_bundles").is_none());
        assert!(
            !serde_json::to_string(&bundle.data)
                .unwrap()
                .contains("research_bundles")
        );
        assert!(bundle.data.messages.iter().any(|message| {
            message
                .content_json
                .contains("\\\"type\\\":\\\"research_bundle\\\"")
                || message
                    .content_json
                    .contains("\"type\":\"research_bundle\"")
        }));

        let (_target_directory, target) = new_store().await;
        target
            .import_bundle(bundle, ImportMode::Merge, false)
            .await
            .unwrap();
        let restored = target
            .get_conversation(conversation.id.clone())
            .await
            .unwrap()
            .unwrap();
        let mut found = false;
        for message in &restored.messages {
            let Ok(parts) = serde_json::from_str::<serde_json::Value>(&message.content_json) else {
                continue;
            };
            let Some(parts) = parts.as_array() else {
                continue;
            };
            for part in parts {
                if part["type"] == "research_bundle" {
                    assert_eq!(part["bundle_id"], "bundle-export");
                    assert_eq!(part["source_count"], 1);
                    found = true;
                }
            }
        }
        assert!(found, "imported message kept the research_bundle part");
        assert!(
            target
                .list_research_bundles_for_run(started.run.id)
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn completed_response_persists_a_bounded_work_trace() {
        let (_dir, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let started = begin(&store, &conversation.id).await;
        store
            .append_event(event(
                &started.run.id,
                1,
                GenerationEventKind::ReasoningDelta {
                    text: "Reviewing the evidence before writing.".into(),
                },
            ))
            .await
            .unwrap();
        store
            .append_event(event(
                &started.run.id,
                2,
                GenerationEventKind::ToolActivity {
                    phase: "search".into(),
                    label: "Searched the fixture index".into(),
                    evidence_id: None,
                    aspect_id: Some("architecture".into()),
                },
            ))
            .await
            .unwrap();
        store
            .append_event(event(
                &started.run.id,
                3,
                GenerationEventKind::Completed {
                    finish_reason: Some("stop".into()),
                    final_text: None,
                    research_paper: None,
                    gaps: vec![],
                },
            ))
            .await
            .unwrap();
        let detail = store
            .get_conversation(conversation.id)
            .await
            .unwrap()
            .unwrap();
        let assistant = detail.messages.last().unwrap();
        let parts: serde_json::Value = serde_json::from_str(&assistant.content_json).unwrap();
        let work = parts
            .as_array()
            .unwrap()
            .iter()
            .find(|part| part["type"] == "work")
            .expect("work trace");
        assert_eq!(work["reasoning"], "Reviewing the evidence before writing.");
        assert_eq!(work["events"][0]["label"], "Searched the fixture index");
        assert_eq!(work["events"][0]["aspect_id"], "architecture");
        assert!(work["duration_ms"].as_i64().unwrap() >= 0);
    }

    #[tokio::test]
    async fn completed_event_with_gaps_persists_a_bounded_gaps_part() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let started = begin(&store, &conversation.id).await;
        store
            .append_event(event(
                &started.run.id,
                1,
                GenerationEventKind::TextDelta {
                    text: "Answer with gaps.".into(),
                },
            ))
            .await
            .unwrap();
        let mut gaps = vec!["x".repeat(400)];
        gaps.extend((0..10).map(|index| format!("gap {index}")));
        gaps.push("gap 0".into());
        store
            .append_event(event(
                &started.run.id,
                2,
                GenerationEventKind::Completed {
                    finish_reason: Some("stop".into()),
                    final_text: None,
                    research_paper: None,
                    gaps,
                },
            ))
            .await
            .unwrap();
        let detail = store
            .get_conversation(conversation.id)
            .await
            .unwrap()
            .unwrap();
        let parts: serde_json::Value =
            serde_json::from_str(&detail.messages.last().unwrap().content_json).unwrap();
        let parts = parts.as_array().unwrap();
        assert_eq!(parts[0]["text"], "Answer with gaps.");
        let gaps = parts
            .iter()
            .find(|part| part["type"] == "gaps")
            .expect("gaps part");
        let items = gaps["items"].as_array().unwrap();
        assert_eq!(items.len(), 8);
        assert_eq!(items[0].as_str().unwrap().chars().count(), 300);
        assert_eq!(items[1], "gap 0");
        assert_eq!(items[7], "gap 6");
        assert_eq!(
            items
                .iter()
                .filter(|item| item.as_str() == Some("gap 0"))
                .count(),
            1
        );
    }

    #[tokio::test]
    async fn failed_event_with_partial_text_commits_generation_incomplete() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let started = begin(&store, &conversation.id).await;
        store
            .append_event(event(
                &started.run.id,
                1,
                GenerationEventKind::TextDelta {
                    text: "Partial answer".into(),
                },
            ))
            .await
            .unwrap();
        let terminal = store
            .append_event(event(
                &started.run.id,
                2,
                GenerationEventKind::Failed {
                    code: "finalization_failed".into(),
                    message: "The final answer failed.".into(),
                },
            ))
            .await
            .unwrap();
        assert_eq!(terminal.run.status, RunStatus::Failed);
        assert_eq!(terminal.run.partial_text, "Partial answer");
        let detail = store
            .get_conversation(conversation.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(detail.messages.len(), 2);
        let parts: serde_json::Value =
            serde_json::from_str(&detail.messages[1].content_json).unwrap();
        let parts = parts.as_array().unwrap();
        assert_eq!(parts[0]["type"], "text");
        assert_eq!(parts[0]["text"], "Partial answer");
        let incomplete = parts
            .iter()
            .find(|part| part["type"] == "generation_incomplete")
            .expect("generation_incomplete part");
        assert_eq!(incomplete["code"], "finalization_failed");
        assert_eq!(incomplete["message"], "The final answer failed.");
    }

    #[test]
    fn legacy_completed_event_json_without_gaps_parses() {
        let event: GenerationEvent = serde_json::from_value(serde_json::json!({
            "version": GENERATION_EVENT_VERSION,
            "run_id": "run-legacy",
            "sequence": 1,
            "event": {
                "type": "completed",
                "finish_reason": "stop",
                "final_text": "legacy"
            }
        }))
        .unwrap();
        let GenerationEventKind::Completed {
            gaps, final_text, ..
        } = event.event
        else {
            panic!("expected a completed event");
        };
        assert!(gaps.is_empty());
        assert_eq!(final_text.as_deref(), Some("legacy"));
    }

    #[tokio::test]
    async fn export_import_round_trips_graph_with_checksum_and_remaps_duplicate_ids() {
        let (_source_dir, source) = new_store().await;
        let conversation = source.create_conversation().await.unwrap();
        let folder = source.create_folder("Portable".into()).await.unwrap();
        source
            .update_conversation_organization(
                conversation.id.clone(),
                Some(true),
                None,
                Some(Some(folder.id)),
            )
            .await
            .unwrap();
        source
            .save_draft(conversation.id.clone(), "private unsent draft".into())
            .await
            .unwrap();
        let started = source
            .begin_run(BeginRun {
                conversation_id: conversation.id.clone(),
                user_content: "searchable portfolio phrase".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec![],
                model_connection_id: "connection-id-only".into(),
                model_id: "model-x".into(),
            })
            .await
            .unwrap();
        source
            .append_event(event(
                &started.run.id,
                1,
                GenerationEventKind::TextDelta {
                    text: "portable answer".into(),
                },
            ))
            .await
            .unwrap();
        source
            .append_event(event(
                &started.run.id,
                2,
                GenerationEventKind::Completed {
                    finish_reason: Some("stop".into()),
                    final_text: None,
                    research_paper: None,
                    gaps: vec![],
                },
            ))
            .await
            .unwrap();
        let assistant_id = source
            .get_conversation(conversation.id.clone())
            .await
            .unwrap()
            .unwrap()
            .messages
            .last()
            .unwrap()
            .id
            .clone();
        source
            .regenerate_message(assistant_id, "connection-id-only".into(), "model-y".into())
            .await
            .unwrap();
        // The in-flight source run is exported but must recover as interrupted in a new instance.
        let bundle = source.export_bundle().await.unwrap();
        assert_eq!(validate_export(&bundle).unwrap().messages, 2);
        let (_target_dir, target) = new_store().await;
        let preview = target
            .import_bundle(bundle.clone(), ImportMode::Merge, true)
            .await
            .unwrap();
        assert_eq!(preview.conversations, 1);
        assert_eq!(preview.existing_id_conflicts, 0);
        target
            .import_bundle(bundle.clone(), ImportMode::Merge, false)
            .await
            .unwrap();
        let first = target.list_conversations(10, 0).await.unwrap();
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].folder_name.as_deref(), Some("Portable"));
        let original_id = first[0].id.clone();
        let restored = target
            .get_conversation(original_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(restored.branches.len(), 2);
        let runs = target
            .latest_run_for_conversation(original_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(runs.status, RunStatus::Interrupted);
        let main_branch = restored
            .branches
            .iter()
            .find(|branch| branch.name == "Main")
            .unwrap();
        target
            .select_branch(original_id.clone(), main_branch.id.clone())
            .await
            .unwrap();
        let original_path = target
            .get_conversation(original_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert!(
            original_path
                .messages
                .iter()
                .any(|message| message.content_json.contains("portable answer"))
        );
        assert!(
            target
                .get_draft(original_id.clone())
                .await
                .unwrap()
                .is_none()
        );
        let search = target
            .search_messages("portfolio".into(), 10, 0, false)
            .await
            .unwrap();
        assert_eq!(search.len(), 1);
        // Importing the same bundle again keeps the original and remaps colliding IDs.
        let duplicate_preview = target
            .import_bundle(bundle, ImportMode::Merge, true)
            .await
            .unwrap();
        assert_eq!(duplicate_preview.existing_id_conflicts, 1);
        target
            .import_bundle(
                serde_json::from_slice(
                    &serde_json::to_vec(&source.export_bundle().await.unwrap()).unwrap(),
                )
                .unwrap(),
                ImportMode::Merge,
                false,
            )
            .await
            .unwrap();
        assert_eq!(target.list_conversations(10, 0).await.unwrap().len(), 2);
        assert!(target.integrity_check().await.unwrap());
    }

    #[tokio::test]
    async fn corrupt_export_is_rejected_before_replace_changes_existing_data() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let mut bundle = store.export_bundle().await.unwrap();
        bundle.data.conversations[0].conversation.title = "tampered".into();
        assert!(
            store
                .import_bundle(bundle, ImportMode::Replace, false)
                .await
                .is_err()
        );
        assert!(
            store
                .get_conversation(conversation.id)
                .await
                .unwrap()
                .is_some()
        );
        assert_eq!(store.list_conversations(10, 0).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn replace_import_refuses_to_delete_a_live_run() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        begin(&store, &conversation.id).await;
        let bundle = store.export_bundle().await.unwrap();
        assert!(
            store
                .import_bundle(bundle, ImportMode::Replace, false)
                .await
                .unwrap_err()
                .0
                .contains("active generations")
        );
        assert!(
            store
                .get_conversation(conversation.id)
                .await
                .unwrap()
                .is_some()
        );
    }

    #[tokio::test]
    async fn branches_a_message_chain_into_a_new_conversation() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        store
            .patch_conversation(
                conversation.id.clone(),
                Some("Original research".into()),
                Some("Keep answers concise.".into()),
                None,
                None,
                Some(false),
                None,
            )
            .await
            .unwrap();
        store
            .save_web_evidence(vec![WebEvidence {
                id: "source-a".into(),
                conversation_id: conversation.id.clone(),
                title: "Source A".into(),
                url: "https://example.com/source".into(),
                snippet: "A source excerpt.".into(),
                trust: "external_untrusted".into(),
                content_snapshot: Some("snapshot".into()),
                snapshot_sha256: Some("hash".into()),
                created_at_ms: 1,
                fetched_at_ms: None,
            }])
            .await
            .unwrap();
        let started = store
            .begin_run(BeginRun {
                conversation_id: conversation.id.clone(),
                user_content: "Cite a source".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec!["source-a".into()],
                model_connection_id: "connection-a".into(),
                model_id: "model-a".into(),
            })
            .await
            .unwrap();
        store
            .append_event(event(
                &started.run.id,
                1,
                GenerationEventKind::TextDelta {
                    text: "Answer with [source:source-a].".into(),
                },
            ))
            .await
            .unwrap();
        store
            .append_event(event(
                &started.run.id,
                2,
                GenerationEventKind::Completed {
                    finish_reason: Some("stop".into()),
                    final_text: None,
                    research_paper: None,
                    gaps: vec![],
                },
            ))
            .await
            .unwrap();
        let detail = store
            .get_conversation(conversation.id.clone())
            .await
            .unwrap()
            .unwrap();
        let assistant = detail.messages.last().unwrap();
        let branched = store
            .branch_message_to_new_conversation(assistant.id.clone())
            .await
            .unwrap();
        assert_eq!(branched.title, "Original research (branch)");
        assert_eq!(
            branched.instructions.as_deref(),
            Some("Keep answers concise.")
        );
        assert!(!branched.model_ui);
        assert_ne!(branched.id, conversation.id);
        let copied = store
            .get_conversation(branched.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(copied.branches.len(), 1);
        assert_eq!(copied.branches[0].name, "Main");
        assert_eq!(copied.messages.len(), 2);
        assert_eq!(copied.messages[0].role, "user");
        assert_eq!(copied.messages[1].role, "assistant");
        assert!(!copied.conversation.model_ui);
        assert_eq!(
            copied.messages[1].parent_id.as_deref(),
            Some(copied.messages[0].id.as_str())
        );
        assert_ne!(copied.messages[0].id, started.user_message.id);
        assert_eq!(
            copied.branches[0].tip_message_id.as_deref(),
            Some(copied.messages[1].id.as_str())
        );
        let evidence = store.list_web_evidence(branched.id.clone()).await.unwrap();
        assert_eq!(evidence.len(), 1);
        assert_eq!(evidence[0].conversation_id, branched.id);
        assert!(store.integrity_check().await.unwrap());
    }

    #[tokio::test]
    async fn edits_and_regenerations_preserve_both_branch_paths_after_restart() {
        let (directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let original = begin(&store, &conversation.id).await;
        store
            .append_event(event(
                &original.run.id,
                1,
                GenerationEventKind::TextDelta {
                    text: "original answer".into(),
                },
            ))
            .await
            .unwrap();
        store
            .append_event(event(
                &original.run.id,
                2,
                GenerationEventKind::Completed {
                    finish_reason: None,
                    final_text: None,
                    research_paper: None,
                    gaps: vec![],
                },
            ))
            .await
            .unwrap();
        let original_assistant = store
            .get_conversation(conversation.id.clone())
            .await
            .unwrap()
            .unwrap()
            .messages
            .last()
            .unwrap()
            .id
            .clone();
        let edited_branch = store
            .edit_message(
                conversation.id.clone(),
                original.user_message.id.clone(),
                "edited prompt".into(),
                None,
            )
            .await
            .unwrap();
        let edit_message_id = edited_branch.tip_message_id.clone().unwrap();
        let edited_run = store
            .generate_for_user_message(edit_message_id, "connection-b".into(), "model-b".into())
            .await
            .unwrap();
        store
            .append_event(event(
                &edited_run.id,
                1,
                GenerationEventKind::TextDelta {
                    text: "new answer".into(),
                },
            ))
            .await
            .unwrap();
        store
            .append_event(event(
                &edited_run.id,
                2,
                GenerationEventKind::Completed {
                    finish_reason: None,
                    final_text: None,
                    research_paper: None,
                    gaps: vec![],
                },
            ))
            .await
            .unwrap();
        let edited_history = store
            .get_conversation(conversation.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(edited_history.messages.len(), 2);
        assert!(
            edited_history.messages[0]
                .content_json
                .contains("edited prompt")
        );
        assert_eq!(edited_history.branches.len(), 2);
        assert_eq!(
            store
                .latest_run_for_conversation(conversation.id.clone())
                .await
                .unwrap()
                .unwrap()
                .id,
            edited_run.id
        );
        assert!(
            store
                .select_branch(conversation.id.clone(), original.run.branch_id.clone())
                .await
                .unwrap()
        );
        assert_eq!(
            store
                .latest_run_for_conversation(conversation.id.clone())
                .await
                .unwrap()
                .unwrap()
                .id,
            original.run.id
        );
        let old_history = store
            .get_conversation(conversation.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert!(
            old_history.messages[0]
                .content_json
                .contains("Explain local storage")
        );
        assert!(
            old_history
                .messages
                .iter()
                .any(|message| message.content_json.contains("original answer"))
        );
        let regenerated = store
            .regenerate_message(original_assistant, "connection-c".into(), "model-c".into())
            .await
            .unwrap();
        assert_eq!(
            regenerated.parent_message_id,
            Some(original.user_message.id.clone())
        );
        store
            .append_event(event(
                &regenerated.id,
                1,
                GenerationEventKind::TextDelta {
                    text: "alternate".into(),
                },
            ))
            .await
            .unwrap();
        store
            .append_event(event(
                &regenerated.id,
                2,
                GenerationEventKind::Completed {
                    finish_reason: None,
                    final_text: None,
                    research_paper: None,
                    gaps: vec![],
                },
            ))
            .await
            .unwrap();
        let reopened = Store::open(directory.path().join("eggui.sqlite3"))
            .await
            .unwrap();
        let detail = reopened
            .get_conversation(conversation.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(detail.branches.len(), 3);
        assert!(
            detail
                .messages
                .iter()
                .any(|message| message.content_json.contains("alternate"))
        );
        assert!(
            !detail
                .messages
                .iter()
                .any(|message| message.content_json.contains("original answer"))
        );
        assert!(reopened.integrity_check().await.unwrap());
    }

    #[tokio::test]
    async fn corrupt_database_fails_startup_and_foreign_keys_reject_orphans() {
        let directory = tempfile::tempdir().unwrap();
        let corrupt = directory.path().join("corrupt.sqlite3");
        std::fs::write(&corrupt, b"not a sqlite database").unwrap();
        assert!(Store::open(corrupt).await.is_err());

        let (_directory, store) = new_store().await;
        let connection = open_connection(store.path()).unwrap();
        assert!(connection.execute(
            "INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES('orphan','missing-conversation','missing-branch',NULL,'user','[]',0)",
            [],
        ).is_err());
        let conversation = store.create_conversation().await.unwrap();
        assert!(
            connection
                .execute(
                    "UPDATE conversations SET selected_branch_id='orphan' WHERE id=?1",
                    [&conversation.id],
                )
                .is_err()
        );
    }

    #[tokio::test]
    async fn conversation_run_completion_is_atomic_idempotent_and_branch_visible() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let started = begin(&store, &conversation.id).await;
        assert_eq!(started.run.status, RunStatus::Queued);
        assert_eq!(started.user_message.parent_id, None);

        let partial = event(
            &started.run.id,
            1,
            GenerationEventKind::TextDelta {
                text: "Hello ".into(),
            },
        );
        assert!(store.append_event(partial.clone()).await.unwrap().inserted);
        assert!(!store.append_event(partial).await.unwrap().inserted);
        assert!(
            store
                .append_event(event(
                    &started.run.id,
                    3,
                    GenerationEventKind::Usage {
                        input_tokens: Some(12),
                        output_tokens: Some(4)
                    }
                ))
                .await
                .is_err()
        );

        let done = event(
            &started.run.id,
            2,
            GenerationEventKind::Completed {
                finish_reason: Some("stop".into()),
                final_text: None,
                research_paper: None,
                gaps: vec![],
            },
        );
        let terminal = store.append_event(done.clone()).await.unwrap();
        assert!(terminal.inserted);
        assert_eq!(terminal.run.status, RunStatus::Completed);
        assert_eq!(terminal.run.partial_text, "Hello ");
        assert!(!store.append_event(done).await.unwrap().inserted);
        assert!(
            store
                .append_event(event(
                    &started.run.id,
                    3,
                    GenerationEventKind::TextDelta {
                        text: "late".into()
                    }
                ))
                .await
                .is_err()
        );

        let detail = store
            .get_conversation(conversation.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(detail.messages.len(), 2);
        assert_eq!(detail.messages[1].role, "assistant");
        let assistant: serde_json::Value =
            serde_json::from_str(&detail.messages[1].content_json).unwrap();
        assert_eq!(assistant[0]["text"], "Hello ");
        assert_eq!(detail.conversation.title, "Explain local storage");
        assert_eq!(
            store
                .events_after(started.run.id, 0, 10)
                .await
                .unwrap()
                .len(),
            2
        );
    }

    #[tokio::test]
    async fn only_one_generation_can_be_admitted_for_a_conversation() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let request = BeginRun {
            conversation_id: conversation.id,
            user_content: "parallel".into(),
            tool: None,
            attachments: vec![],
            evidence_ids: vec![],
            model_connection_id: "connection-a".into(),
            model_id: "model-a".into(),
        };
        let (first, second) =
            tokio::join!(store.begin_run(request.clone()), store.begin_run(request));
        assert_ne!(first.is_ok(), second.is_ok());
        assert!(
            first
                .err()
                .or(second.err())
                .unwrap()
                .0
                .contains("already has an active generation")
        );
    }

    #[tokio::test]
    async fn active_conversation_ids_track_live_runs() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let started = begin(&store, &conversation.id).await;
        let active = store.active_conversation_ids().await.unwrap();
        assert_eq!(active.len(), 1);
        assert!(active.contains(&conversation.id));
        store.cancel_run(started.run.id).await.unwrap();
        assert!(store.active_conversation_ids().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn global_active_generation_admission_is_bounded() {
        let (_directory, store) = new_store().await;
        for _ in 0..MAX_ACTIVE_RUNS {
            let conversation = store.create_conversation().await.unwrap();
            begin(&store, &conversation.id).await;
        }
        let conversation = store.create_conversation().await.unwrap();
        let error = store
            .begin_run(BeginRun {
                conversation_id: conversation.id,
                user_content: "ninth active run".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec![],
                model_connection_id: "connection-a".into(),
                model_id: "model-a".into(),
            })
            .await
            .unwrap_err();
        assert!(error.0.contains("active generation limit"));
    }

    #[tokio::test]
    async fn cancellation_is_atomic_idempotent_and_rejects_late_provider_events() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let started = begin(&store, &conversation.id).await;
        store
            .append_event(event(
                &started.run.id,
                1,
                GenerationEventKind::TextDelta {
                    text: "partial".into(),
                },
            ))
            .await
            .unwrap();
        let cancelled = store.cancel_run(started.run.id.clone()).await.unwrap();
        assert_eq!(cancelled.status, RunStatus::Cancelled);
        assert_eq!(cancelled.last_sequence, 2);
        assert_eq!(cancelled.partial_text, "partial");
        assert_eq!(
            store
                .cancel_run(started.run.id.clone())
                .await
                .unwrap()
                .last_sequence,
            2
        );
        assert!(
            store
                .append_event(event(
                    &started.run.id,
                    3,
                    GenerationEventKind::Completed {
                        finish_reason: None,
                        final_text: None,
                        research_paper: None,
                        gaps: vec![],
                    }
                ))
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn retry_creates_a_new_run_for_the_same_user_message() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let failed = begin(&store, &conversation.id).await;
        store
            .append_event(event(
                &failed.run.id,
                1,
                GenerationEventKind::Failed {
                    code: "provider_rate_limited".into(),
                    message: "Retry later.".into(),
                },
            ))
            .await
            .unwrap();
        let retry = store.retry_run(failed.run.id.clone()).await.unwrap();
        assert_ne!(retry.id, failed.run.id);
        assert_eq!(retry.status, RunStatus::Queued);
        assert_eq!(retry.parent_message_id, failed.run.parent_message_id);
        let history = store
            .get_conversation(conversation.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(history.messages.len(), 1);
        assert_eq!(history.messages[0].role, "user");
    }

    #[tokio::test]
    async fn oversized_events_are_rejected_without_advancing_the_journal() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let started = begin(&store, &conversation.id).await;
        let result = store
            .append_event(event(
                &started.run.id,
                1,
                GenerationEventKind::TextDelta {
                    text: "x".repeat(MAX_EVENT_BYTES),
                },
            ))
            .await;
        assert!(result.is_err());
        assert_eq!(
            store
                .get_run(started.run.id)
                .await
                .unwrap()
                .unwrap()
                .last_sequence,
            0
        );
    }

    #[tokio::test]
    async fn excessive_total_output_settles_as_a_persisted_failure() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let started = begin(&store, &conversation.id).await;
        let mut result = None;
        for sequence in 1..=36 {
            result = Some(
                store
                    .append_event(event(
                        &started.run.id,
                        sequence,
                        GenerationEventKind::TextDelta {
                            text: "x".repeat(60_000),
                        },
                    ))
                    .await
                    .unwrap(),
            );
            if result.as_ref().unwrap().run.status.is_terminal() {
                break;
            }
        }
        let failed = result.unwrap();
        assert_eq!(failed.run.status, RunStatus::Failed);
        assert!(failed.run.partial_text.len() <= MAX_GENERATED_OUTPUT_BYTES);
        assert!(
            matches!(store.events_after(started.run.id, failed.run.last_sequence - 1, 10).await.unwrap()[0].event,
            GenerationEventKind::Failed { ref code, .. } if code == "generation_output_too_large")
        );
    }

    #[tokio::test]
    async fn restart_marks_active_runs_interrupted_and_keeps_partial_text() {
        let (directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let started = begin(&store, &conversation.id).await;
        store
            .append_event(event(
                &started.run.id,
                1,
                GenerationEventKind::TextDelta {
                    text: "partial answer".into(),
                },
            ))
            .await
            .unwrap();
        let reopened = Store::open(directory.path().join("eggui.sqlite3"))
            .await
            .unwrap();
        let recovered = reopened
            .get_run(started.run.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(recovered.status, RunStatus::Interrupted);
        assert_eq!(recovered.partial_text, "partial answer");
        assert_eq!(recovered.last_sequence, 2);
        let events = reopened.events_after(started.run.id, 0, 10).await.unwrap();
        assert!(matches!(
            events.last().unwrap().event,
            GenerationEventKind::Interrupted
        ));
    }

    #[test]
    fn crash_child_process_leaves_an_active_partial_run_for_recovery() {
        let Ok(path) = std::env::var("EGGUI_STORE_CRASH_PATH") else {
            return;
        };
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let run_id = runtime.block_on(async {
            let store = Store::open(path.clone()).await.unwrap();
            let conversation = store.create_conversation().await.unwrap();
            let run = begin(&store, &conversation.id).await;
            store
                .append_event(event(
                    &run.run.id,
                    1,
                    GenerationEventKind::TextDelta {
                        text: "survives process kill".into(),
                    },
                ))
                .await
                .unwrap();
            run.run.id
        });
        let ready_path = format!("{path}.ready");
        std::fs::write(format!("{ready_path}.tmp"), run_id).unwrap();
        std::fs::rename(format!("{ready_path}.tmp"), ready_path).unwrap();
        loop {
            std::thread::park();
        }
    }

    #[test]
    fn killed_process_recovers_partial_run_as_interrupted() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("eggui.sqlite3");
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "tests::crash_child_process_leaves_an_active_partial_run_for_recovery",
                "--nocapture",
            ])
            .env("EGGUI_STORE_CRASH_PATH", &path)
            .spawn()
            .unwrap();
        let ready_path = std::path::PathBuf::from(format!("{}.ready", path.display()));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !ready_path.exists() && std::time::Instant::now() < deadline {
            if let Some(status) = child.try_wait().unwrap() {
                panic!("child exited before making its run durable: {status}");
            }
            std::thread::yield_now();
        }
        assert!(
            ready_path.exists(),
            "child did not make the active run durable"
        );
        let run_id = std::fs::read_to_string(ready_path).unwrap();
        child.kill().unwrap();
        child.wait().unwrap();

        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let recovered = Store::open(path.clone()).await.unwrap();
            let found = recovered.get_run(run_id.clone()).await.unwrap();
            assert!(
                found.is_some(),
                "run {run_id} is missing from {} after recovery",
                path.display()
            );
            let run = found.unwrap();
            assert_eq!(run.status, RunStatus::Interrupted);
            assert_eq!(run.partial_text, "survives process kill");
            let events = recovered.events_after(run_id, 0, 10).await.unwrap();
            assert!(matches!(
                events.last().unwrap().event,
                GenerationEventKind::Interrupted
            ));
        });
    }

    fn memory_input(
        scope: &str,
        folder_id: Option<&str>,
        kind: &str,
        title: &str,
        content: &str,
        pinned: bool,
    ) -> NewMemory {
        NewMemory {
            scope: scope.into(),
            folder_id: folder_id.map(str::to_owned),
            kind: kind.into(),
            title: title.into(),
            content: content.into(),
            retrieval_keys: String::new().into(),
            confidence: Some(0.9),
            importance: Some(3),
            sensitivity: None,
            pinned: Some(pinned),
            origin: None,
            entities: Vec::new(),
            source_conversation_id: None,
            source_message_id: None,
            source_run_id: None,
            source_label: None,
            source_excerpt: None,
        }
    }

    #[tokio::test]
    async fn schema_eight_upgrades_to_scoped_memory_defaults_without_data_loss() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("v8.sqlite3");
        let connection = open_connection(&path).unwrap();
        for migration in [
            include_str!("../migrations/0001_initial.sql"),
            include_str!("../migrations/0002_message_branches.sql"),
            include_str!("../migrations/0003_search_organization_drafts.sql"),
            include_str!("../migrations/0004_attachments.sql"),
            include_str!("../migrations/0005_web_evidence.sql"),
            include_str!("../migrations/0006_conversation_instructions.sql"),
            include_str!("../migrations/0007_run_instructions_snapshot.sql"),
            include_str!("../migrations/0008_web_search_defaults.sql"),
        ] {
            connection.execute_batch(migration).unwrap();
        }
        let now = now_ms();
        connection.execute_batch("BEGIN").unwrap();
        connection.execute("INSERT INTO conversations(id,title,created_at_ms,updated_at_ms,selected_branch_id,archived,pinned,instructions,model_web_search) VALUES('legacy','legacy chat',?1,?1,'legacy-branch',0,0,NULL,0)", [now]).unwrap();
        connection.execute("INSERT INTO branches(id,conversation_id,name,tip_message_id,created_at_ms) VALUES('legacy-branch','legacy','Main',NULL,?1)", [now]).unwrap();
        connection.execute("INSERT INTO folders(id,name,created_at_ms) VALUES('legacy-folder','Legacy project',?1)", [now]).unwrap();
        connection.execute_batch("COMMIT").unwrap();
        drop(connection);
        let store = Store::open(path).await.unwrap();
        assert!(store.integrity_check().await.unwrap());
        assert!(store.memory_enabled().await.unwrap());
        let conversation = store
            .get_conversation("legacy".into())
            .await
            .unwrap()
            .unwrap();
        assert!(conversation.conversation.memory_enabled);
        let folders = store.list_folders().await.unwrap();
        assert_eq!(folders.len(), 1);
        assert_eq!(folders[0].memory_mode, "project_only");
        assert!(
            store
                .list_memories(MemoryQuery::default())
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            store
                .retrieve_memories(None, "anything".into(), 8)
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn memory_scope_crud_fts_retrieval_and_cascade_are_enforced() {
        let (_directory, store) = new_store().await;
        let folder = store.create_folder("Work".into()).await.unwrap();
        let global = store
            .create_memory(memory_input(
                "global",
                None,
                "preference",
                "Concise answers",
                "The owner prefers concise answers.",
                false,
            ))
            .await
            .unwrap();
        let project = store
            .create_memory(memory_input(
                "project",
                Some(&folder.id),
                "decision",
                "Postgres database",
                "This project uses PostgreSQL 16 with WAL archiving.",
                false,
            ))
            .await
            .unwrap();

        assert!(
            store
                .create_memory(memory_input(
                    "global",
                    Some(&folder.id),
                    "fact",
                    "Invalid",
                    "Global memory cannot name a project.",
                    false,
                ))
                .await
                .is_err()
        );
        assert!(
            store
                .create_memory(memory_input(
                    "project",
                    None,
                    "fact",
                    "Invalid",
                    "Project memory requires a project.",
                    false,
                ))
                .await
                .is_err()
        );
        let mut credential = memory_input(
            "global",
            None,
            "other",
            "Provider key",
            "api_key = sk-abcdefghijklmnopqrstuvwxyz",
            false,
        );
        credential.sensitivity = Some("sensitive".into());
        assert!(store.create_memory(credential).await.is_err());

        let global_hits = store
            .retrieve_memories(None, "concise postgres".into(), 8)
            .await
            .unwrap();
        assert_eq!(global_hits.len(), 1);
        assert_eq!(global_hits[0].item.id, global.id);
        let project_hits = store
            .retrieve_memories(Some(folder.id.clone()), "concise postgres".into(), 8)
            .await
            .unwrap();
        assert_eq!(project_hits.len(), 1);
        assert_eq!(project_hits[0].item.id, project.id);

        let patch = MemoryPatch {
            title: Some("Terse answers".into()),
            pinned: Some(true),
            entities: Some(vec!["Answer style".into()]),
            ..Default::default()
        };
        let updated = store
            .update_memory(global.id.clone(), patch)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(updated.title, "Terse answers");
        assert!(updated.pinned);
        assert_eq!(updated.entities, vec!["Answer style".to_owned()]);

        let searched = store
            .list_memories(MemoryQuery {
                q: Some("postgres".into()),
                scope: Some("project".into()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(searched.len(), 1);
        assert_eq!(searched[0].id, project.id);

        assert!(store.delete_memory(global.id.clone()).await.unwrap());
        assert!(
            store
                .list_memories(MemoryQuery {
                    q: Some("terse".into()),
                    ..Default::default()
                })
                .await
                .unwrap()
                .is_empty()
        );

        // Project deletion cascades project memory but leaves global memory.
        let survivor = store
            .create_memory(memory_input(
                "global",
                None,
                "fact",
                "Global survivor",
                "Global memory survives project deletion.",
                false,
            ))
            .await
            .unwrap();
        let connection = open_connection(store.path()).unwrap();
        connection
            .execute("DELETE FROM folders WHERE id=?1", [&folder.id])
            .unwrap();
        drop(connection);
        let remaining = store.list_memories(MemoryQuery::default()).await.unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, survivor.id);
        assert!(
            store
                .retrieve_memories(Some(folder.id.clone()), "postgres".into(), 8)
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn memory_pause_flag_and_conversation_scope_stay_honest() {
        let (_directory, store) = new_store().await;
        assert!(store.memory_enabled().await.unwrap());
        store.set_memory_enabled(false).await.unwrap();
        assert!(!store.memory_enabled().await.unwrap());
        store.set_memory_enabled(true).await.unwrap();

        let folder = store.create_folder("Alpha".into()).await.unwrap();
        let conversation = store.create_conversation().await.unwrap();
        let updated = store
            .patch_conversation(
                conversation.id.clone(),
                None,
                None,
                None,
                Some(false),
                None,
                None,
            )
            .await
            .unwrap()
            .unwrap();
        assert!(!updated.memory_enabled);
        assert_eq!(
            store
                .conversation_memory_enabled(conversation.id.clone())
                .await
                .unwrap(),
            Some(false)
        );
        let moved = store
            .set_folder_memory_mode(folder.id.clone(), "inherit_global".into())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(moved.memory_mode, "inherit_global");
        assert!(
            store
                .set_folder_memory_mode(folder.id.clone(), "sometimes".into())
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn memory_snapshot_backs_assistant_sources_and_usage_without_entering_fts() {
        let (_directory, store) = new_store().await;
        let memory = store
            .create_memory(memory_input(
                "global",
                None,
                "profile",
                "Name preference",
                "The owner is called David.",
                true,
            ))
            .await
            .unwrap();
        let conversation = store.create_conversation().await.unwrap();
        let started = begin(&store, &conversation.id).await;
        let snapshot = MemorySnapshot {
            status: "ok".into(),
            policy: Some("global".into()),
            scope: Some("global".into()),
            inherited_global: false,
            retrieval_version: MEMORY_RETRIEVAL_VERSION,
            item_ids: vec![memory.id.clone()],
            items: vec![MemorySource {
                id: memory.id.clone(),
                title: memory.title.clone(),
                kind: memory.kind.clone(),
                scope: memory.scope.clone(),
            }],
            scores: vec![123.0],
            rendered_bytes: 42,
            rendered: "render".into(),
            conversation_summary_version: None,
            project_summary_version: None,
        };
        assert!(
            store
                .set_run_memory_snapshot(started.run.id.clone(), Some(snapshot.clone()))
                .await
                .unwrap()
        );
        assert_eq!(
            store
                .memory_snapshot_for_run(started.run.id.clone())
                .await
                .unwrap()
                .unwrap()
                .status,
            "ok"
        );
        store
            .append_event(event(
                &started.run.id,
                1,
                GenerationEventKind::TextDelta {
                    text: "Hello David.".into(),
                },
            ))
            .await
            .unwrap();
        store
            .append_event(event(
                &started.run.id,
                2,
                GenerationEventKind::Completed {
                    finish_reason: None,
                    final_text: None,
                    research_paper: None,
                    gaps: vec![],
                },
            ))
            .await
            .unwrap();
        let detail = store
            .get_conversation(conversation.id.clone())
            .await
            .unwrap()
            .unwrap();
        let assistant = detail
            .messages
            .iter()
            .find(|message| message.role == "assistant")
            .unwrap();
        assert!(assistant.content_json.contains("memory_sources"));
        assert!(assistant.content_json.contains(&memory.id));
        let stored = store
            .list_memories(MemoryQuery {
                q: Some(memory.title.clone()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(stored[0].use_count, 1);
        assert!(stored[0].last_used_at_ms.is_some());
        assert!(
            store
                .search_messages("preference".into(), 10, 0, false)
                .await
                .unwrap()
                .is_empty(),
            "memory metadata must not enter ordinary message search"
        );
    }

    #[tokio::test]
    async fn memory_export_import_round_trips_scope_provenance_and_snapshots() {
        let (_directory, store) = new_store().await;
        let folder = store.create_folder("Portal".into()).await.unwrap();
        let conversation = store.create_conversation().await.unwrap();
        let started = begin(&store, &conversation.id).await;
        store
            .create_memory(memory_input(
                "global",
                None,
                "preference",
                "Short replies",
                "The owner likes short replies.",
                false,
            ))
            .await
            .unwrap();
        let mut project_input = memory_input(
            "project",
            Some(&folder.id),
            "decision",
            "Use Rust",
            "The portal server uses Rust.",
            true,
        );
        project_input.source_conversation_id = Some(conversation.id.clone());
        project_input.source_message_id = Some(started.user_message.id.clone());
        project_input.source_run_id = Some(started.run.id.clone());
        project_input.source_label = Some("Portal kickoff".into());
        project_input.source_excerpt = Some("We agreed to use Rust.".into());
        let project = store.create_memory(project_input).await.unwrap();
        store
            .set_run_memory_snapshot(
                started.run.id.clone(),
                Some(MemorySnapshot {
                    status: "ok".into(),
                    item_ids: vec![project.id.clone()],
                    ..Default::default()
                }),
            )
            .await
            .unwrap();
        let bundle = store.export_bundle().await.unwrap();
        assert_eq!(bundle.format_version, 3);
        assert_eq!(bundle.data.memories.len(), 2);
        assert!(bundle.data.runs[0].memory_snapshot.is_some());

        let (_second_directory, second) = new_store().await;
        let preview = second
            .import_bundle(bundle.clone(), ImportMode::Merge, false)
            .await
            .unwrap();
        assert_eq!(preview.memories, 2);
        let imported = second.list_memories(MemoryQuery::default()).await.unwrap();
        assert_eq!(imported.len(), 2);
        let imported_project = imported
            .iter()
            .find(|item| item.scope == "project")
            .unwrap();
        assert_eq!(
            imported_project.folder_id.as_deref(),
            Some(folder.id.as_str())
        );
        assert!(imported_project.source_conversation_id.is_some());
        assert_eq!(
            imported_project.source_label.as_deref(),
            Some("Portal kickoff")
        );
        let imported_global = second
            .list_memories(MemoryQuery {
                scope: Some("global".into()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(imported_global.len(), 1);

        // A replace import clears every memory, including global memory.
        let (_third_directory, third) = new_store().await;
        third
            .create_memory(memory_input(
                "global",
                None,
                "fact",
                "Stale memory",
                "This must be removed by a replace import.",
                false,
            ))
            .await
            .unwrap();
        third
            .import_bundle(bundle, ImportMode::Replace, false)
            .await
            .unwrap();
        let after_replace = third.list_memories(MemoryQuery::default()).await.unwrap();
        assert_eq!(after_replace.len(), 2);
        assert!(
            !after_replace
                .iter()
                .any(|item| item.title == "Stale memory")
        );

        // Format 2 imports remain supported.
        let (_fourth_directory, fourth) = new_store().await;
        let mut legacy = store.export_bundle().await.unwrap();
        legacy.data.memories.clear();
        legacy.data.format_version = 2;
        legacy.format_version = 2;
        legacy.sha256 = checksum(&legacy.data).unwrap();
        fourth
            .import_bundle(legacy, ImportMode::Merge, false)
            .await
            .unwrap();
        assert!(
            fourth
                .list_memories(MemoryQuery::default())
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn conversation_deletion_retains_memory_provenance_unless_requested() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let started = begin(&store, &conversation.id).await;
        let mut input = memory_input(
            "global",
            None,
            "fact",
            "Derived fact",
            "A fact learned from a chat.",
            false,
        );
        input.source_conversation_id = Some(conversation.id.clone());
        input.source_message_id = Some(started.user_message.id);
        input.source_run_id = Some(started.run.id);
        let memory = store.create_memory(input).await.unwrap();
        assert!(
            store
                .delete_conversation(conversation.id.clone())
                .await
                .unwrap()
        );
        let retained = store.list_memories(MemoryQuery::default()).await.unwrap();
        assert_eq!(retained.len(), 1);
        assert_eq!(retained[0].id, memory.id);
        assert!(retained[0].source_conversation_id.is_none());
        assert!(retained[0].source_message_id.is_none());

        let second_conversation = store.create_conversation().await.unwrap();
        let second_run = begin(&store, &second_conversation.id).await;
        let mut input = memory_input(
            "global",
            None,
            "fact",
            "Deleted fact",
            "A fact the owner chose to delete with its chat.",
            false,
        );
        input.source_conversation_id = Some(second_conversation.id.clone());
        input.source_run_id = Some(second_run.run.id);
        store.create_memory(input).await.unwrap();
        assert!(
            store
                .delete_conversation_with_memory(second_conversation.id.clone(), true)
                .await
                .unwrap()
        );
        let remaining = store.list_memories(MemoryQuery::default()).await.unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, memory.id);
    }

    #[tokio::test]
    async fn memory_index_rebuilds_and_empty_queries_are_safe() {
        let (_directory, store) = new_store().await;
        store
            .create_memory(memory_input(
                "global",
                None,
                "fact",
                "Quoted punctuation",
                "Uses \"quotes\" and Ünïcode labels.",
                false,
            ))
            .await
            .unwrap();
        let connection = open_connection(store.path()).unwrap();
        connection.execute("DELETE FROM memory_fts", []).unwrap();
        drop(connection);
        store.rebuild_memory_index().await.unwrap();
        assert_eq!(
            store
                .list_memories(MemoryQuery {
                    q: Some("Ünïcode".into()),
                    ..Default::default()
                })
                .await
                .unwrap()
                .len(),
            1
        );
        assert!(
            store
                .list_memories(MemoryQuery {
                    q: Some("   ".into()),
                    ..Default::default()
                })
                .await
                .unwrap()
                .len()
                == 1
        );
        assert!(
            store
                .retrieve_memories(None, "\"unterminated (".into(), 8)
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn schema_nine_upgrades_to_extraction_schema_and_preserves_memory() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("v9.sqlite3");
        let connection = open_connection(&path).unwrap();
        for migration in [
            include_str!("../migrations/0001_initial.sql"),
            include_str!("../migrations/0002_message_branches.sql"),
            include_str!("../migrations/0003_search_organization_drafts.sql"),
            include_str!("../migrations/0004_attachments.sql"),
            include_str!("../migrations/0005_web_evidence.sql"),
            include_str!("../migrations/0006_conversation_instructions.sql"),
            include_str!("../migrations/0007_run_instructions_snapshot.sql"),
            include_str!("../migrations/0008_web_search_defaults.sql"),
            include_str!("../migrations/0009_scoped_memory.sql"),
        ] {
            connection.execute_batch(migration).unwrap();
        }
        let now = now_ms();
        connection.execute_batch("BEGIN").unwrap();
        connection.execute("INSERT INTO conversations(id,title,created_at_ms,updated_at_ms,selected_branch_id,archived,pinned,instructions,model_web_search) VALUES('c','chat',?1,?1,'b',0,0,NULL,0)", [now]).unwrap();
        connection.execute("INSERT INTO branches(id,conversation_id,name,tip_message_id,created_at_ms) VALUES('b','c','Main',NULL,?1)", [now]).unwrap();
        connection
            .execute(
                "INSERT INTO folders(id,name,created_at_ms) VALUES('f','Project',?1)",
                [now],
            )
            .unwrap();
        connection.execute("INSERT INTO memories(id,scope,folder_id,kind,title,content,retrieval_keys,confidence,importance,sensitivity,pinned,origin,status,valid_from_ms,created_at_ms,updated_at_ms) VALUES('m2','project','f','fact','Replacement','Current content','key',0.8,3,'normal',1,'manual','active',?1,?1,?1)", [now]).unwrap();
        connection.execute("INSERT INTO memories(id,scope,folder_id,kind,title,content,retrieval_keys,confidence,importance,sensitivity,pinned,origin,status,valid_from_ms,valid_to_ms,superseded_by,created_at_ms,updated_at_ms) VALUES('m','project','f','fact','Title','Content','key',0.8,3,'normal',1,'manual','superseded',?1,?1,'m2',?1,?1)", [now]).unwrap();
        connection.execute("INSERT INTO memory_entities(memory_id,entity,display) VALUES('m','postgres','PostgreSQL')", []).unwrap();
        connection.execute_batch("COMMIT").unwrap();
        drop(connection);
        let store = Store::open(path).await.unwrap();
        assert!(store.integrity_check().await.unwrap());
        assert!(store.memory_auto_capture().await.unwrap());
        assert!(!store.memory_sensitive_auto_capture().await.unwrap());
        let memories = store.list_memories(MemoryQuery::default()).await.unwrap();
        assert_eq!(memories.len(), 2);
        let superseded = memories.iter().find(|memory| memory.id == "m").unwrap();
        assert_eq!(superseded.status, "superseded");
        assert_eq!(superseded.superseded_by.as_deref(), Some("m2"));
        assert_eq!(superseded.entities, vec!["PostgreSQL".to_owned()]);
        assert!(!superseded.user_edited);
        assert!(
            store
                .list_memories(MemoryQuery {
                    q: Some("postgres".into()),
                    ..Default::default()
                })
                .await
                .unwrap()
                .len()
                == 1
        );
        assert!(
            store
                .apply_memory_candidates(
                    "project".into(),
                    Some("f".into()),
                    vec![MemoryCandidate {
                        memory: memory_input(
                            "project",
                            Some("f"),
                            "fact",
                            "Inferred",
                            "An inferred project fact.",
                            false
                        ),
                        supersede_id: None,
                    }],
                )
                .await
                .unwrap()
                .0
                .len()
                == 1
        );
    }

    #[tokio::test]
    async fn summaries_jobs_and_candidate_batches_are_durable_and_idempotent() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let started = begin(&store, &conversation.id).await;
        assert!(store.memory_auto_capture().await.unwrap());
        assert!(!store.memory_sensitive_auto_capture().await.unwrap());
        store.set_memory_auto_capture(false).await.unwrap();
        assert!(!store.memory_auto_capture().await.unwrap());
        store.set_memory_sensitive_auto_capture(true).await.unwrap();
        assert!(store.memory_sensitive_auto_capture().await.unwrap());

        let first = store
            .upsert_conversation_summary(
                conversation.id.clone(),
                started.run.branch_id.clone(),
                Some(started.user_message.id.clone()),
                "First bounded summary.".into(),
            )
            .await
            .unwrap();
        assert_eq!(first.version, 1);
        let second = store
            .upsert_conversation_summary(
                conversation.id.clone(),
                started.run.branch_id.clone(),
                Some(started.user_message.id.clone()),
                "Second bounded summary.".into(),
            )
            .await
            .unwrap();
        assert_eq!(second.version, 2);
        assert_eq!(second.summary, "Second bounded summary.");

        let folder = store.create_folder("Project".into()).await.unwrap();
        let project_summary = store
            .upsert_project_summary(folder.id.clone(), "Project context.".into())
            .await
            .unwrap();
        assert_eq!(project_summary.source_version, 1);
        assert_eq!(
            store
                .project_summary(folder.id.clone())
                .await
                .unwrap()
                .unwrap()
                .summary,
            "Project context."
        );

        let input = NewMemoryJob {
            conversation_id: conversation.id.clone(),
            branch_id: started.run.branch_id.clone(),
            through_message_id: started.user_message.id.clone(),
            run_id: Some(started.run.id.clone()),
            model_connection_id: "connection".into(),
            model_id: "model".into(),
        };
        let job = store.enqueue_memory_job(input.clone()).await.unwrap();
        assert_eq!(job.state, "queued");
        assert!(job.next_attempt_at_ms > now_ms());
        let duplicate = store.enqueue_memory_job(input.clone()).await.unwrap();
        assert_eq!(duplicate.id, job.id);
        let mut newer = input.clone();
        newer.through_message_id = "newer-message".into();
        let coalesced = store.enqueue_memory_job(newer.clone()).await.unwrap();
        assert_eq!(coalesced.id, job.id);
        assert_eq!(coalesced.through_message_id, "newer-message");

        assert!(store.due_memory_jobs(4).await.unwrap().is_empty());
        let claimed = store
            .claim_memory_job(job.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(claimed.state, "running");
        assert_eq!(claimed.attempts, 1);
        assert!(
            store
                .claim_memory_job(job.id.clone())
                .await
                .unwrap()
                .is_none()
        );
        store
            .finish_memory_job(job.id.clone(), "done".into(), None)
            .await
            .unwrap();
        let done = store.enqueue_memory_job(newer).await.unwrap();
        assert_eq!(done.state, "done");
        assert_eq!(
            store.memory_job_counts().await.unwrap().get("done"),
            Some(&1)
        );

        let failing = store
            .enqueue_memory_job(NewMemoryJob {
                conversation_id: conversation.id.clone(),
                branch_id: started.run.branch_id.clone(),
                through_message_id: "another-message".into(),
                run_id: None,
                model_connection_id: "connection".into(),
                model_id: "model".into(),
            })
            .await
            .unwrap();
        let claimed = store
            .claim_memory_job(failing.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(claimed.state, "running");
        store
            .retry_memory_job(failing.id.clone(), Some("timeout".into()))
            .await
            .unwrap();
        let retried = store.memory_job_counts().await.unwrap();
        assert_eq!(retried.get("queued"), Some(&1));
        store.claim_memory_job(failing.id.clone()).await.unwrap();
        store.recover_memory_jobs().await.unwrap();
        assert!(
            store
                .cancel_memory_jobs_for_conversation(conversation.id.clone())
                .await
                .unwrap()
                >= 1
        );
        assert!(
            store
                .delete_conversation(conversation.id.clone())
                .await
                .unwrap()
        );
        assert!(store.memory_job_counts().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn automatic_candidates_dedupe_supersede_and_respect_owner_edits() {
        let (_directory, store) = new_store().await;
        let folder = store.create_folder("Project".into()).await.unwrap();
        let mut first = memory_input(
            "project",
            Some(&folder.id),
            "decision",
            "Database",
            "The project uses PostgreSQL.",
            false,
        );
        first.origin = Some("inferred".into());
        let (created, superseded) = store
            .apply_memory_candidates(
                "project".into(),
                Some(folder.id.clone()),
                vec![MemoryCandidate {
                    memory: first.clone(),
                    supersede_id: None,
                }],
            )
            .await
            .unwrap();
        assert_eq!(created.len(), 1);
        assert!(superseded.is_empty());
        assert_eq!(created[0].origin, "inferred");
        assert!(!created[0].user_edited);
        let original_id = created[0].id.clone();

        // Exact normalized duplicates are skipped.
        let (duplicate_created, _) = store
            .apply_memory_candidates(
                "project".into(),
                Some(folder.id.clone()),
                vec![MemoryCandidate {
                    memory: first,
                    supersede_id: None,
                }],
            )
            .await
            .unwrap();
        assert!(duplicate_created.is_empty());

        // A contradiction creates a new item and marks the prior one superseded.
        let mut replacement = memory_input(
            "project",
            Some(&folder.id),
            "decision",
            "Database",
            "The project now uses SQLite.",
            false,
        );
        replacement.origin = Some("inferred".into());
        let (created, superseded) = store
            .apply_memory_candidates(
                "project".into(),
                Some(folder.id.clone()),
                vec![MemoryCandidate {
                    memory: replacement,
                    supersede_id: Some(original_id.clone()),
                }],
            )
            .await
            .unwrap();
        assert_eq!(created.len(), 1);
        assert_eq!(superseded, vec![original_id.clone()]);
        let all = store.list_memories(MemoryQuery::default()).await.unwrap();
        let old = all.iter().find(|item| item.id == original_id).unwrap();
        assert_eq!(old.status, "superseded");
        assert!(old.valid_to_ms.is_some());
        assert_eq!(old.superseded_by.as_deref(), Some(created[0].id.as_str()));

        // Owner-edited active items are protected from automatic supersession.
        let protected = store
            .create_memory(memory_input(
                "project",
                Some(&folder.id),
                "decision",
                "Owner decision",
                "The owner decided to keep release notes short.",
                false,
            ))
            .await
            .unwrap();
        let edit = MemoryPatch {
            content: Some("The owner decided to keep release notes short and dated.".into()),
            ..Default::default()
        };
        let edited = store
            .update_memory(protected.id.clone(), edit)
            .await
            .unwrap()
            .unwrap();
        assert!(edited.user_edited);
        let mut third = memory_input(
            "project",
            Some(&folder.id),
            "decision",
            "Owner decision",
            "An inferred contradictory decision.",
            false,
        );
        third.origin = Some("inferred".into());
        let (created, superseded) = store
            .apply_memory_candidates(
                "project".into(),
                Some(folder.id.clone()),
                vec![MemoryCandidate {
                    memory: third,
                    supersede_id: Some(protected.id.clone()),
                }],
            )
            .await
            .unwrap();
        assert_eq!(created.len(), 1);
        assert!(superseded.is_empty());
        let stored = store.list_memories(MemoryQuery::default()).await.unwrap();
        let protected_now = stored.iter().find(|item| item.id == protected.id).unwrap();
        assert_eq!(protected_now.status, "active");
        assert!(protected_now.user_edited);
    }

    #[tokio::test]
    async fn inherited_global_retrieval_keeps_project_priority_and_isolation() {
        let (_directory, store) = new_store().await;
        let folder = store.create_folder("Alpha".into()).await.unwrap();
        let global = store
            .create_memory(memory_input(
                "global",
                None,
                "preference",
                "Concise",
                "The owner prefers concise answers.",
                false,
            ))
            .await
            .unwrap();
        let project = store
            .create_memory(memory_input(
                "project",
                Some(&folder.id),
                "decision",
                "Concise project",
                "Alpha uses concise release notes.",
                false,
            ))
            .await
            .unwrap();
        let project_only = store
            .retrieve_memories_with_policy(Some(folder.id.clone()), false, "concise".into(), 8)
            .await
            .unwrap();
        assert_eq!(project_only.len(), 1);
        assert_eq!(project_only[0].item.id, project.id);
        let inherited = store
            .retrieve_memories_with_policy(Some(folder.id.clone()), true, "concise".into(), 8)
            .await
            .unwrap();
        assert_eq!(inherited.len(), 2);
        assert_eq!(inherited[0].item.id, project.id);
        let global_only = store
            .retrieve_memories_with_policy(None, true, "concise".into(), 8)
            .await
            .unwrap();
        assert_eq!(global_only.len(), 1);
        assert_eq!(global_only[0].item.id, global.id);
    }
    /// The schema-14 fixture applies migrations 0001–0014 directly so the
    /// upgrade path is the real one, not a rebuilt shape.
    fn schema_fourteen_migrations() -> [&'static str; 14] {
        [
            include_str!("../migrations/0001_initial.sql"),
            include_str!("../migrations/0002_message_branches.sql"),
            include_str!("../migrations/0003_search_organization_drafts.sql"),
            include_str!("../migrations/0004_attachments.sql"),
            include_str!("../migrations/0005_web_evidence.sql"),
            include_str!("../migrations/0006_conversation_instructions.sql"),
            include_str!("../migrations/0007_run_instructions_snapshot.sql"),
            include_str!("../migrations/0008_web_search_defaults.sql"),
            include_str!("../migrations/0009_scoped_memory.sql"),
            include_str!("../migrations/0010_memory_extraction.sql"),
            include_str!("../migrations/0011_research_bundles.sql"),
            include_str!("../migrations/0012_conversation_model_ui.sql"),
            include_str!("../migrations/0013_widget_snapshots.sql"),
            include_str!("../migrations/0014_conversation_model_plugins.sql"),
        ]
    }

    #[tokio::test]
    async fn schema_fourteen_upgrades_to_project_identity_and_instructions() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("v14.sqlite3");
        let connection = open_connection(&path).unwrap();
        for migration in schema_fourteen_migrations() {
            connection.execute_batch(migration).unwrap();
        }
        let now = now_ms();
        connection.execute_batch("BEGIN").unwrap();
        connection.execute("INSERT INTO conversations(id,title,created_at_ms,updated_at_ms,selected_branch_id,archived,pinned,instructions,model_web_search,memory_enabled,model_ui,model_plugins) VALUES('legacy','Legacy chat',?1,?1,'legacy-branch',0,0,'Keep it brief.',1,1,1,0)", [now]).unwrap();
        connection.execute("INSERT INTO branches(id,conversation_id,name,tip_message_id,created_at_ms) VALUES('legacy-branch','legacy','Main','legacy-message',?1)", [now]).unwrap();
        connection.execute("INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES('legacy-message','legacy','legacy-branch',NULL,'assistant','[{\"type\":\"text\",\"text\":\"answer\"}]',?1)", [now]).unwrap();
        connection.execute("INSERT INTO folders(id,name,created_at_ms,memory_mode) VALUES('legacy-folder','Legacy project',?1,'inherit_global')", [now]).unwrap();
        connection.execute("INSERT INTO conversation_folders(conversation_id,folder_id) VALUES('legacy','legacy-folder')", []).unwrap();
        connection.execute("INSERT INTO memories(id,scope,folder_id,kind,title,content,status,valid_from_ms,created_at_ms,updated_at_ms) VALUES('legacy-memory','project','legacy-folder','fact','Legacy fact','A remembered fact.','active',?1,?1,?1)", [now]).unwrap();
        connection.execute("INSERT INTO runs(id,conversation_id,branch_id,parent_message_id,model_connection_id,model_id,status,last_sequence,partial_text,partial_reasoning,checkpoint_sequence,instructions_snapshot,memory_snapshot_json,created_at_ms,updated_at_ms) VALUES('legacy-run','legacy','legacy-branch','legacy-message','conn','model','failed',2,'','',2,'Keep it brief.',NULL,?1,?1)", [now]).unwrap();
        connection.execute_batch("COMMIT").unwrap();
        let before: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(before, 14);
        drop(connection);

        let store = Store::open(path.clone()).await.unwrap();
        assert!(store.integrity_check().await.unwrap());
        let version: i64 = open_connection(store.path())
            .unwrap()
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, 15);
        assert_eq!(version, SCHEMA_VERSION);

        let folders = store.list_folders().await.unwrap();
        assert_eq!(folders.len(), 1);
        assert_eq!(folders[0].name, "Legacy project");
        assert_eq!(folders[0].memory_mode, "inherit_global");
        assert!(!folders[0].pinned);
        assert_eq!(folders[0].icon, "folder");
        assert_eq!(folders[0].color, "slate");
        assert_eq!(folders[0].instructions, None);

        let detail = store
            .get_conversation("legacy".into())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            detail.conversation.folder_id.as_deref(),
            Some("legacy-folder")
        );
        assert_eq!(
            detail.conversation.instructions.as_deref(),
            Some("Keep it brief.")
        );
        let run = store.get_run("legacy-run".into()).await.unwrap().unwrap();
        assert_eq!(run.status, RunStatus::Failed);
        assert_eq!(run.instructions_snapshot.as_deref(), Some("Keep it brief."));
        assert_eq!(run.project_instructions_snapshot, None);
        assert_eq!(
            store
                .list_memories(MemoryQuery {
                    scope: Some("project".into()),
                    folder_id: Some("legacy-folder".into()),
                    ..Default::default()
                })
                .await
                .unwrap()
                .len(),
            1
        );

        // A database written by a newer binary refuses to open.
        drop(store);
        let connection = open_connection(&path).unwrap();
        connection.pragma_update(None, "user_version", 16).unwrap();
        drop(connection);
        let error = Store::open(path).await.unwrap_err();
        assert!(error.0.contains("newer than this EggUI version"));
    }

    #[tokio::test]
    async fn folder_list_is_pin_first_and_updates_each_field_safely() {
        let (_directory, store) = new_store().await;
        let alpha = store.create_folder("Alpha".into()).await.unwrap();
        let beta = store.create_folder("beta".into()).await.unwrap();
        let gamma = store.create_folder("Gamma".into()).await.unwrap();
        assert!(!alpha.pinned);
        assert_eq!(alpha.icon, DEFAULT_PROJECT_ICON);
        assert_eq!(alpha.color, DEFAULT_PROJECT_COLOR);
        assert_eq!(alpha.instructions, None);

        // Pinned first, then case-insensitive name, then id.
        store
            .update_folder(gamma.id.clone(), None, Some(true), None, None, None, None)
            .await
            .unwrap()
            .unwrap();
        store
            .update_folder(beta.id.clone(), None, Some(true), None, None, None, None)
            .await
            .unwrap()
            .unwrap();
        let names = store
            .list_folders()
            .await
            .unwrap()
            .into_iter()
            .map(|folder| folder.name)
            .collect::<Vec<_>>();
        assert_eq!(names, vec!["beta", "Gamma", "Alpha"]);

        // Every field patches alone and in combination.
        let updated = store
            .update_folder(
                alpha.id.clone(),
                Some("   Renamed project   ".into()),
                Some(true),
                Some("rocket".into()),
                Some("violet".into()),
                Some("   Follow the house style.   ".into()),
                Some("off".into()),
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(updated.name, "Renamed project");
        assert!(updated.pinned);
        assert_eq!(updated.icon, "rocket");
        assert_eq!(updated.color, "violet");
        assert_eq!(
            updated.instructions.as_deref(),
            Some("Follow the house style.")
        );
        assert_eq!(updated.memory_mode, "off");
        assert_eq!(
            store
                .list_folders()
                .await
                .unwrap()
                .into_iter()
                .map(|folder| folder.name)
                .collect::<Vec<_>>(),
            vec!["beta", "Gamma", "Renamed project"],
            "updated rows keep pin-first ordering"
        );

        // An empty instruction patch clears the column.
        let cleared = store
            .update_folder(
                alpha.id.clone(),
                None,
                None,
                None,
                None,
                Some("   ".into()),
                None,
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(cleared.instructions, None);

        // 8,000 bytes is accepted; 8,001 is rejected.
        let limit = "x".repeat(MAX_PROJECT_INSTRUCTIONS_BYTES);
        let stored = store
            .update_folder(
                alpha.id.clone(),
                None,
                None,
                None,
                None,
                Some(limit.clone()),
                None,
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(stored.instructions.as_deref(), Some(limit.as_str()));
        let error = store
            .update_folder(
                alpha.id.clone(),
                None,
                None,
                None,
                None,
                Some("x".repeat(MAX_PROJECT_INSTRUCTIONS_BYTES + 1)),
                None,
            )
            .await
            .unwrap_err();
        assert_eq!(error.0, PROJECT_INSTRUCTIONS_INVALID);

        // Name bounds are byte bounds after trimming.
        let long_name = "n".repeat(MAX_PROJECT_NAME_BYTES);
        let renamed = store
            .update_folder(
                alpha.id.clone(),
                Some(long_name.clone()),
                None,
                None,
                None,
                None,
                None,
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(renamed.name, long_name);
        let error = store
            .update_folder(
                alpha.id.clone(),
                Some("n".repeat(MAX_PROJECT_NAME_BYTES + 1)),
                None,
                None,
                None,
                None,
                None,
            )
            .await
            .unwrap_err();
        assert_eq!(error.0, PROJECT_NAME_INVALID);
        let error = store
            .update_folder(
                alpha.id.clone(),
                Some("   ".into()),
                None,
                None,
                None,
                None,
                None,
            )
            .await
            .unwrap_err();
        assert_eq!(error.0, PROJECT_NAME_INVALID);

        // Key shape is open but bounded.
        for good in ["folder", "book-open", "chart-line", "wrench2", "a"] {
            let folder = store
                .update_folder(
                    alpha.id.clone(),
                    None,
                    None,
                    Some(good.into()),
                    None,
                    None,
                    None,
                )
                .await
                .unwrap()
                .unwrap();
            assert_eq!(folder.icon, good);
        }
        for bad in [
            "Folder".to_owned(),
            "folder!".to_owned(),
            "-folder".to_owned(),
            "folder_1".to_owned(),
            String::new(),
            "a".repeat(MAX_PROJECT_KEY_BYTES + 1),
        ] {
            let error = store
                .update_folder(alpha.id.clone(), None, None, Some(bad), None, None, None)
                .await
                .unwrap_err();
            assert_eq!(error.0, PROJECT_ICON_INVALID);
            let error = store
                .update_folder(
                    alpha.id.clone(),
                    None,
                    None,
                    None,
                    Some("Not A Color".into()),
                    None,
                    None,
                )
                .await
                .unwrap_err();
            assert_eq!(error.0, PROJECT_COLOR_INVALID);
        }

        // Memory mode uses the existing three values.
        let error = store
            .update_folder(
                alpha.id.clone(),
                None,
                None,
                None,
                None,
                None,
                Some("sometimes".into()),
            )
            .await
            .unwrap_err();
        assert_eq!(error.0, PROJECT_MEMORY_MODE_INVALID);

        // Duplicate names are rejected without touching the row.
        let error = store
            .update_folder(
                beta.id.clone(),
                Some("Gamma".into()),
                None,
                None,
                None,
                None,
                None,
            )
            .await
            .unwrap_err();
        assert_eq!(error.0, PROJECT_NAME_DUPLICATE);
        let beta_now = store
            .list_folders()
            .await
            .unwrap()
            .into_iter()
            .find(|folder| folder.id == beta.id)
            .unwrap();
        assert_eq!(beta_now.name, "beta");

        // A rejected patch never writes the valid half.
        let error = store
            .update_folder(
                gamma.id.clone(),
                Some("Gamma renamed".into()),
                None,
                Some("Bad".into()),
                None,
                None,
                None,
            )
            .await
            .unwrap_err();
        assert_eq!(error.0, PROJECT_ICON_INVALID);
        let gamma_now = store
            .list_folders()
            .await
            .unwrap()
            .into_iter()
            .find(|folder| folder.id == gamma.id)
            .unwrap();
        assert_eq!(gamma_now.name, "Gamma");
        assert!(gamma_now.pinned);

        // A missing project is not an error, it is `None`.
        assert!(
            store
                .update_folder("missing".into(), None, Some(true), None, None, None, None)
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn folder_delete_keeps_conversations_and_drops_project_memory_and_summary() {
        let (_directory, store) = new_store().await;
        let folder = store.create_folder("Alpha".into()).await.unwrap();
        let conversation = store
            .create_conversation_in_folder(Some(folder.id.clone()))
            .await
            .unwrap();
        store
            .create_memory(memory_input(
                "project",
                Some(&folder.id),
                "fact",
                "Project fact",
                "Alpha remembers this fact.",
                false,
            ))
            .await
            .unwrap();
        store
            .create_memory(memory_input(
                "global",
                None,
                "preference",
                "Global preference",
                "The owner prefers concise answers.",
                false,
            ))
            .await
            .unwrap();
        store
            .upsert_project_summary(folder.id.clone(), "Alpha summary.".into())
            .await
            .unwrap();
        assert!(
            store
                .project_summary(folder.id.clone())
                .await
                .unwrap()
                .is_some()
        );
        let connection = open_connection(store.path()).unwrap();
        connection
            .execute(
                "INSERT INTO memory_jobs(id,conversation_id,branch_id,through_message_id,run_id,model_connection_id,model_id,state,attempts,idempotency_key,next_attempt_at_ms,first_queued_at_ms,created_at_ms,updated_at_ms) VALUES('job-1',?1,?2,'message-1',NULL,'connection','model','queued',0,'job-1',?3,?3,?3,?3)",
                params![conversation.id, conversation.selected_branch_id, now_ms()],
            )
            .unwrap();
        drop(connection);

        assert!(store.delete_folder(folder.id.clone()).await.unwrap());
        assert!(!store.delete_folder(folder.id.clone()).await.unwrap());

        let detail = store
            .get_conversation(conversation.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert!(detail.conversation.folder_id.is_none());
        assert!(detail.conversation.folder_name.is_none());
        assert_eq!(store.list_conversations(10, 0).await.unwrap().len(), 1);
        assert!(
            store
                .project_summary(folder.id.clone())
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            store
                .list_memories(MemoryQuery {
                    scope: Some("project".into()),
                    ..Default::default()
                })
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            store
                .list_memories(MemoryQuery {
                    scope: Some("global".into()),
                    ..Default::default()
                })
                .await
                .unwrap()
                .len(),
            1
        );
        // Jobs are kept, but a queued job is settled as cancelled so the worker
        // cannot promote project text into global memory after the delete.
        assert_eq!(
            store.table_counts().await.unwrap().get("memory_jobs"),
            Some(&1)
        );
        let (state, last_error): (String, Option<String>) = open_connection(store.path())
            .unwrap()
            .query_row(
                "SELECT state,last_error FROM memory_jobs WHERE id='job-1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(state, "cancelled");
        assert_eq!(last_error.as_deref(), Some(PROJECT_DELETED));
        assert!(store.due_memory_jobs(10).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn conversation_create_in_folder_assigns_or_rejects_missing() {
        let (_directory, store) = new_store().await;
        let folder = store.create_folder("Alpha".into()).await.unwrap();
        let filed = store
            .create_conversation_in_folder(Some(folder.id.clone()))
            .await
            .unwrap();
        assert_eq!(filed.folder_id.as_deref(), Some(folder.id.as_str()));
        assert_eq!(filed.folder_name.as_deref(), Some("Alpha"));
        let listed = store.list_conversations(10, 0).await.unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].folder_id.as_deref(), Some(folder.id.as_str()));
        assert_eq!(listed[0].folder_name.as_deref(), Some("Alpha"));

        let unfiled = store.create_conversation().await.unwrap();
        assert!(unfiled.folder_id.is_none());
        assert!(unfiled.folder_name.is_none());

        let branches_before = store.table_counts().await.unwrap().get("branches").copied();
        let error = store
            .create_conversation_in_folder(Some("missing".into()))
            .await
            .unwrap_err();
        assert_eq!(error.0, PROJECT_NOT_FOUND);
        assert_eq!(store.list_conversations(10, 0).await.unwrap().len(), 2);
        assert_eq!(
            store.table_counts().await.unwrap().get("branches").copied(),
            branches_before,
            "a missing project leaves no branch behind"
        );
    }

    #[tokio::test]
    async fn conversation_list_in_folder_is_recency_ordered_and_paged() {
        let (_directory, store) = new_store().await;
        let alpha = store.create_folder("Alpha".into()).await.unwrap();
        let beta = store.create_folder("Beta".into()).await.unwrap();
        let older = store
            .create_conversation_in_folder(Some(alpha.id.clone()))
            .await
            .unwrap();
        let newer = store
            .create_conversation_in_folder(Some(alpha.id.clone()))
            .await
            .unwrap();
        let elsewhere = store
            .create_conversation_in_folder(Some(beta.id.clone()))
            .await
            .unwrap();
        let unfiled = store.create_conversation().await.unwrap();
        let connection = open_connection(store.path()).unwrap();
        connection
            .execute(
                "UPDATE conversations SET updated_at_ms=?2 WHERE id=?1",
                params![older.id, 1_000],
            )
            .unwrap();
        connection
            .execute(
                "UPDATE conversations SET updated_at_ms=?2 WHERE id=?1",
                params![newer.id, 2_000],
            )
            .unwrap();
        drop(connection);

        let listed = store
            .list_conversations_in_folder(alpha.id.clone(), 10, 0)
            .await
            .unwrap();
        assert_eq!(
            listed
                .iter()
                .map(|item| item.id.clone())
                .collect::<Vec<_>>(),
            vec![newer.id.clone(), older.id.clone()]
        );
        assert!(
            listed
                .iter()
                .all(|item| item.folder_name.as_deref() == Some("Alpha"))
        );

        let first_page = store
            .list_conversations_in_folder(alpha.id.clone(), 1, 0)
            .await
            .unwrap();
        let second_page = store
            .list_conversations_in_folder(alpha.id.clone(), 1, 1)
            .await
            .unwrap();
        assert_eq!(first_page.len(), 1);
        assert_eq!(first_page[0].id, newer.id);
        assert_eq!(second_page.len(), 1);
        assert_eq!(second_page[0].id, older.id);

        store
            .update_conversation_organization(older.id.clone(), None, Some(true), None)
            .await
            .unwrap();
        let after_archive = store
            .list_conversations_in_folder(alpha.id.clone(), 10, 0)
            .await
            .unwrap();
        assert_eq!(after_archive.len(), 1);
        assert_eq!(after_archive[0].id, newer.id);

        let beta_listed = store
            .list_conversations_in_folder(beta.id.clone(), 10, 0)
            .await
            .unwrap();
        assert_eq!(beta_listed.len(), 1);
        assert_eq!(beta_listed[0].id, elsewhere.id);
        assert!(
            !store
                .list_conversations_in_folder(alpha.id, 10, 0)
                .await
                .unwrap()
                .iter()
                .any(|item| item.id == unfiled.id)
        );
        assert!(
            store
                .list_conversations_in_folder("missing".into(), 10, 0)
                .await
                .unwrap()
                .is_empty()
        );
    }

    async fn conversation_with_instructions(
        store: &Store,
        project: Option<&str>,
        conversation: Option<&str>,
    ) -> String {
        let folder_id = match project {
            Some(text) => {
                let folder = store
                    .create_folder(format!("Project {}", Uuid::new_v4()))
                    .await
                    .unwrap();
                store
                    .update_folder(
                        folder.id.clone(),
                        None,
                        None,
                        None,
                        None,
                        Some(text.into()),
                        None,
                    )
                    .await
                    .unwrap();
                Some(folder.id)
            }
            None => None,
        };
        let summary = store
            .create_conversation_in_folder(folder_id)
            .await
            .unwrap();
        if let Some(text) = conversation {
            store
                .patch_conversation(
                    summary.id.clone(),
                    None,
                    Some(text.into()),
                    None,
                    None,
                    None,
                    None,
                )
                .await
                .unwrap();
        }
        summary.id
    }

    async fn start_fixture_run(store: &Store, conversation_id: &str) -> RunRecord {
        store
            .begin_run(BeginRun {
                conversation_id: conversation_id.into(),
                user_content: "Explain local storage".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec![],
                model_connection_id: "connection-a".into(),
                model_id: "model-a".into(),
            })
            .await
            .unwrap()
            .run
    }

    #[tokio::test]
    async fn run_instruction_snapshots_cover_creation_paths_and_retry() {
        let (_directory, store) = new_store().await;
        let cases: [(Option<&str>, Option<&str>); 4] = [
            (None, None),
            (Some("Project rules."), None),
            (None, Some("Conversation rules.")),
            (Some("Project rules."), Some("Conversation rules.")),
        ];

        for (project, conversation) in cases {
            let conversation_id =
                conversation_with_instructions(&store, project, conversation).await;
            let run = start_fixture_run(&store, &conversation_id).await;
            assert_eq!(run.project_instructions_snapshot.as_deref(), project);
            assert_eq!(run.instructions_snapshot.as_deref(), conversation);
            let loaded = store.get_run(run.id.clone()).await.unwrap().unwrap();
            assert_eq!(loaded.project_instructions_snapshot.as_deref(), project);
            assert_eq!(loaded.instructions_snapshot.as_deref(), conversation);
            store.cancel_run(run.id).await.unwrap();
        }

        for (project, conversation) in cases {
            let conversation_id =
                conversation_with_instructions(&store, project, conversation).await;
            let assistant = completed_assistant(&store, &conversation_id, "answer").await;
            let run = store
                .regenerate_message(assistant, "connection-a".into(), "model-a".into())
                .await
                .unwrap();
            assert_eq!(run.project_instructions_snapshot.as_deref(), project);
            assert_eq!(run.instructions_snapshot.as_deref(), conversation);
            store.cancel_run(run.id).await.unwrap();
        }

        for (project, conversation) in cases {
            let conversation_id =
                conversation_with_instructions(&store, project, conversation).await;
            let started = begin(&store, &conversation_id).await;
            store.cancel_run(started.run.id).await.unwrap();
            let run = store
                .generate_for_user_message(
                    started.user_message.id,
                    "connection-a".into(),
                    "model-a".into(),
                )
                .await
                .unwrap();
            assert_eq!(run.project_instructions_snapshot.as_deref(), project);
            assert_eq!(run.instructions_snapshot.as_deref(), conversation);
            store.cancel_run(run.id).await.unwrap();
        }

        // A retry reproduces the failed run's snapshots, never current text.
        let project = store.create_folder("Alpha".into()).await.unwrap();
        store
            .update_folder(
                project.id.clone(),
                None,
                None,
                None,
                None,
                Some("Original project rules.".into()),
                None,
            )
            .await
            .unwrap();
        let conversation_id =
            conversation_with_instructions(&store, None, Some("Original conversation rules."))
                .await;
        store
            .update_conversation_organization(
                conversation_id.clone(),
                None,
                None,
                Some(Some(project.id.clone())),
            )
            .await
            .unwrap();
        let failed = start_fixture_run(&store, &conversation_id).await;
        store
            .append_event(event(
                &failed.id,
                1,
                GenerationEventKind::Failed {
                    code: "fixture".into(),
                    message: "fixture failure".into(),
                },
            ))
            .await
            .unwrap();
        store
            .update_folder(
                project.id.clone(),
                None,
                None,
                None,
                None,
                Some("Edited project rules.".into()),
                None,
            )
            .await
            .unwrap();
        store
            .patch_conversation(
                conversation_id.clone(),
                None,
                Some("Edited conversation rules.".into()),
                None,
                None,
                None,
                None,
            )
            .await
            .unwrap();
        let retried = store.retry_run(failed.id.clone()).await.unwrap();
        assert_eq!(
            retried.project_instructions_snapshot.as_deref(),
            Some("Original project rules.")
        );
        assert_eq!(
            retried.instructions_snapshot.as_deref(),
            Some("Original conversation rules.")
        );

        // A pre-M007 run keeps a null project snapshot, even when the chat has
        // since moved into a project, and a retry keeps it null.
        let conversation_id =
            conversation_with_instructions(&store, None, Some("Legacy conversation rules.")).await;
        let legacy = start_fixture_run(&store, &conversation_id).await;
        store
            .update_conversation_organization(
                conversation_id.clone(),
                None,
                None,
                Some(Some(project.id.clone())),
            )
            .await
            .unwrap();
        let unchanged = store.get_run(legacy.id.clone()).await.unwrap().unwrap();
        assert_eq!(unchanged.project_instructions_snapshot, None);
        assert_eq!(
            unchanged.instructions_snapshot.as_deref(),
            Some("Legacy conversation rules."),
            "moving a chat changes future runs only"
        );
        store
            .append_event(event(
                &legacy.id,
                1,
                GenerationEventKind::Failed {
                    code: "fixture".into(),
                    message: "fixture failure".into(),
                },
            ))
            .await
            .unwrap();
        let retried_legacy = store.retry_run(legacy.id).await.unwrap();
        assert_eq!(retried_legacy.project_instructions_snapshot, None);
        assert_eq!(
            retried_legacy.instructions_snapshot.as_deref(),
            Some("Legacy conversation rules.")
        );
        store.cancel_run(retried_legacy.id).await.unwrap();

        // The next run after the move picks up the project text.
        let next = start_fixture_run(&store, &conversation_id).await;
        assert_eq!(
            next.project_instructions_snapshot.as_deref(),
            Some("Edited project rules.")
        );
        assert_eq!(
            next.instructions_snapshot.as_deref(),
            Some("Legacy conversation rules.")
        );
    }

    #[tokio::test]
    async fn export_format_six_round_trips_project_identity_and_run_snapshots() {
        let (_directory, source) = new_store().await;
        let folder = source.create_folder("Alpha".into()).await.unwrap();
        source
            .update_folder(
                folder.id.clone(),
                Some("Alpha project".into()),
                Some(true),
                Some("rocket".into()),
                Some("violet".into()),
                Some("Prefer short answers.".into()),
                Some("inherit_global".into()),
            )
            .await
            .unwrap();
        let conversation = source
            .create_conversation_in_folder(Some(folder.id.clone()))
            .await
            .unwrap();
        source
            .patch_conversation(
                conversation.id.clone(),
                None,
                Some("Cite sources.".into()),
                None,
                None,
                None,
                None,
            )
            .await
            .unwrap();
        let run = start_fixture_run(&source, &conversation.id).await;

        let bundle = source.export_bundle().await.unwrap();
        assert_eq!(bundle.format_version, 6);
        assert_eq!(bundle.data.format_version, 6);
        let exported = &bundle.data.folders[0];
        assert_eq!(exported.name, "Alpha project");
        assert!(exported.pinned);
        assert_eq!(exported.icon, "rocket");
        assert_eq!(exported.color, "violet");
        assert_eq!(
            exported.instructions.as_deref(),
            Some("Prefer short answers.")
        );
        assert_eq!(exported.memory_mode, "inherit_global");
        assert_eq!(
            bundle.data.runs[0].project_instructions_snapshot.as_deref(),
            Some("Prefer short answers.")
        );
        assert_eq!(
            bundle.data.runs[0].instructions_snapshot.as_deref(),
            Some("Cite sources.")
        );
        assert_eq!(
            serde_json::to_value(&bundle).unwrap()["data"]["folders"][0]["pinned"],
            serde_json::json!(true)
        );

        // The checksum covers the new fields.
        let mut tampered = bundle.clone();
        tampered.data.folders[0].name = "Tampered".into();
        let error = source
            .import_bundle(tampered, ImportMode::Merge, false)
            .await
            .unwrap_err();
        assert_eq!(error.0, "Export checksum does not match its contents.");

        let (_directory, target) = new_store().await;
        target
            .import_bundle(bundle, ImportMode::Replace, false)
            .await
            .unwrap();
        let imported = target.list_folders().await.unwrap();
        assert_eq!(imported.len(), 1);
        assert!(imported[0].pinned);
        assert_eq!(imported[0].icon, "rocket");
        assert_eq!(imported[0].color, "violet");
        assert_eq!(
            imported[0].instructions.as_deref(),
            Some("Prefer short answers.")
        );
        assert_eq!(imported[0].memory_mode, "inherit_global");
        let detail = target
            .get_conversation(conversation.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            detail.conversation.folder_name.as_deref(),
            Some("Alpha project")
        );
        let imported_run = target.get_run(run.id).await.unwrap().unwrap();
        assert_eq!(
            imported_run.project_instructions_snapshot.as_deref(),
            Some("Prefer short answers.")
        );
        assert_eq!(
            imported_run.instructions_snapshot.as_deref(),
            Some("Cite sources.")
        );

        // A bundle without project metadata still writes the older formats and
        // imports when carried in an older envelope.
        let (_directory, plain) = new_store().await;
        let _ = plain.create_folder("Defaults".into()).await.unwrap();
        let plain_bundle = plain.export_bundle().await.unwrap();
        assert_eq!(plain_bundle.format_version, 3);
        let mut format_five = plain_bundle;
        format_five.format_version = 5;
        format_five.data.format_version = 5;
        format_five.sha256 = checksum(&format_five.data).unwrap();
        let (_directory, five_target) = new_store().await;
        five_target
            .import_bundle(format_five, ImportMode::Merge, false)
            .await
            .unwrap();
        let five_folders = five_target.list_folders().await.unwrap();
        assert_eq!(five_folders.len(), 1);
        assert_eq!(five_folders[0].icon, DEFAULT_PROJECT_ICON);
        assert_eq!(five_folders[0].color, DEFAULT_PROJECT_COLOR);
        assert!(!five_folders[0].pinned);
        assert_eq!(five_folders[0].instructions, None);
    }

    #[tokio::test]
    async fn export_below_six_rejects_project_metadata_and_merge_keeps_local_identity() {
        let (_directory, source) = new_store().await;
        let folder = source.create_folder("Alpha".into()).await.unwrap();
        source
            .update_folder(
                folder.id.clone(),
                None,
                Some(true),
                Some("rocket".into()),
                Some("violet".into()),
                Some("Imported rules.".into()),
                None,
            )
            .await
            .unwrap();
        let conversation = source
            .create_conversation_in_folder(Some(folder.id.clone()))
            .await
            .unwrap();
        let run = start_fixture_run(&source, &conversation.id).await;
        let bundle = source.export_bundle().await.unwrap();
        assert_eq!(bundle.format_version, 6);

        let (_directory, guard_target) = new_store().await;
        let mut downgraded = bundle.clone();
        downgraded.format_version = 5;
        downgraded.data.format_version = 5;
        downgraded.sha256 = checksum(&downgraded.data).unwrap();
        let error = guard_target
            .import_bundle(downgraded, ImportMode::Merge, false)
            .await
            .unwrap_err();
        assert_eq!(error.0, "Export format does not support project metadata.");
        assert!(guard_target.list_folders().await.unwrap().is_empty());

        let mut snapshot_only = bundle.clone();
        for folder in &mut snapshot_only.data.folders {
            folder.pinned = false;
            folder.icon = DEFAULT_PROJECT_ICON.into();
            folder.color = DEFAULT_PROJECT_COLOR.into();
            folder.instructions = None;
        }
        snapshot_only.format_version = 5;
        snapshot_only.data.format_version = 5;
        snapshot_only.sha256 = checksum(&snapshot_only.data).unwrap();
        let error = guard_target
            .import_bundle(snapshot_only, ImportMode::Merge, false)
            .await
            .unwrap_err();
        assert_eq!(
            error.0,
            "Export format does not support project instructions."
        );

        // Merge keeps the local project's identity and instructions.
        let (_directory, local) = new_store().await;
        let local_folder = local.create_folder("Alpha".into()).await.unwrap();
        local
            .update_folder(
                local_folder.id.clone(),
                None,
                Some(false),
                Some("star".into()),
                Some("blue".into()),
                Some("Local rules.".into()),
                None,
            )
            .await
            .unwrap();
        local
            .import_bundle(bundle.clone(), ImportMode::Merge, false)
            .await
            .unwrap();
        let merged = local.list_folders().await.unwrap();
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].id, local_folder.id);
        assert!(!merged[0].pinned);
        assert_eq!(merged[0].icon, "star");
        assert_eq!(merged[0].color, "blue");
        assert_eq!(merged[0].instructions.as_deref(), Some("Local rules."));
        assert_eq!(
            local
                .get_conversation(conversation.id.clone())
                .await
                .unwrap()
                .unwrap()
                .conversation
                .folder_id
                .as_deref(),
            Some(local_folder.id.as_str())
        );

        // Replace is the explicit overwrite path.
        let (_directory, replaced) = new_store().await;
        let stale = replaced.create_folder("Alpha".into()).await.unwrap();
        replaced
            .update_folder(
                stale.id.clone(),
                None,
                Some(false),
                Some("star".into()),
                None,
                None,
                None,
            )
            .await
            .unwrap();
        replaced
            .import_bundle(bundle, ImportMode::Replace, false)
            .await
            .unwrap();
        let restored = replaced.list_folders().await.unwrap();
        assert_eq!(restored.len(), 1);
        assert!(restored[0].pinned);
        assert_eq!(restored[0].icon, "rocket");
        assert_eq!(restored[0].color, "violet");
        assert_eq!(restored[0].instructions.as_deref(), Some("Imported rules."));
        assert_eq!(
            replaced
                .get_run(run.id)
                .await
                .unwrap()
                .unwrap()
                .project_instructions_snapshot
                .as_deref(),
            Some("Imported rules.")
        );
    }
}
