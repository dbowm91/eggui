//! Shared client API DTOs mirrored from the frozen web wire surface.
//!
//! This module contains transport-only shapes; store rows remain private to the store.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Health {
    pub version: f64,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Connection {
    pub id: String,
    pub name: String,
    pub base_url: String,
    #[serde(default)]
    #[schemars(required)]
    pub models_url: Option<String>,
    pub authentication_configured: bool,
    pub send_opencode_session: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ConnectionInput {
    pub name: String,
    pub base_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub models_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clear_models_url: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key_env: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clear_credentials: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub send_opencode_session: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum ImageCapability {
    #[serde(rename = "allowed")]
    Allowed,
    #[serde(rename = "blocked")]
    Blocked,
    #[serde(rename = "unknown")]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ThinkingCapability {
    pub levels: Vec<String>,
    #[serde(default)]
    #[schemars(required)]
    pub default: Option<String>,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum ModelCapabilitySource {
    #[serde(rename = "owner")]
    Owner,
    #[serde(rename = "env")]
    Env,
    #[serde(rename = "provider")]
    Provider,
    #[serde(rename = "unknown")]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Model {
    pub id: String,
    #[serde(default)]
    #[schemars(required)]
    pub owned_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_modalities: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_capability: Option<ImageCapability>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capability_source: Option<ModelCapabilitySource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking: Option<ThinkingCapability>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Conversation {
    pub id: String,
    pub title: String,
    pub created_at_ms: f64,
    pub updated_at_ms: f64,
    pub selected_branch_id: String,
    pub archived: bool,
    pub pinned: bool,
    #[serde(default)]
    #[schemars(required)]
    pub folder_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub folder_name: Option<String>,
    /// The page this chat belongs to. The server always
    /// serializes it; an ordinary chat carries null.
    #[serde(default)]
    #[schemars(required)]
    pub page_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_web_search: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_ui: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_plugins: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generating: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Message {
    pub id: String,
    pub conversation_id: String,
    pub branch_id: String,
    #[serde(default)]
    #[schemars(required)]
    pub parent_id: Option<String>,
    pub role: String,
    pub content_json: String,
    pub created_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Branch {
    pub id: String,
    pub conversation_id: String,
    pub name: String,
    #[serde(default)]
    #[schemars(required)]
    pub tip_message_id: Option<String>,
    pub created_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SearchResult {
    pub message_id: String,
    pub conversation_id: String,
    pub conversation_title: String,
    pub branch_id: String,
    pub branch_name: String,
    pub role: String,
    pub snippet: String,
    pub created_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum MemoryMode {
    #[serde(rename = "project_only")]
    ProjectOnly,
    #[serde(rename = "inherit_global")]
    InheritGlobal,
    #[serde(rename = "off")]
    Off,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Folder {
    pub id: String,
    pub name: String,
    pub created_at_ms: f64,
    pub memory_mode: MemoryMode,
    pub pinned: bool,
    pub icon: String,
    pub color: String,
    #[serde(default)]
    #[schemars(required)]
    pub instructions: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FolderPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_mode: Option<MemoryMode>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Draft {
    pub conversation_id: String,
    pub content: String,
    pub updated_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WidgetSnapshotRow(pub std::collections::BTreeMap<String, WidgetSnapshotCell>);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum WidgetSnapshotCell {
    String(String),
    Number(f64),
    Boolean(bool),
    Null(()),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WidgetSnapshot {
    pub message_id: String,
    pub widget_id: String,
    pub spec_sha256: String,
    pub columns: Vec<String>,
    pub rows: Vec<WidgetSnapshotRow>,
    pub row_count: f64,
    pub truncated: bool,
    pub computed_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WidgetSnapshotInput {
    pub widget_id: String,
    pub spec_sha256: String,
    pub columns: Vec<String>,
    pub rows: Vec<WidgetSnapshotRow>,
    pub row_count: f64,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum AttachmentKind {
    #[serde(rename = "image_png")]
    ImagePng,
    #[serde(rename = "image_jpeg")]
    ImageJpeg,
    #[serde(rename = "image_gif")]
    ImageGif,
    #[serde(rename = "image_webp")]
    ImageWebp,
    #[serde(rename = "pdf")]
    Pdf,
    #[serde(rename = "text")]
    Text,
    #[serde(rename = "docx")]
    Docx,
    #[serde(rename = "xlsx")]
    Xlsx,
    #[serde(rename = "pptx")]
    Pptx,
    #[serde(rename = "opaque")]
    Opaque,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum AttachmentExtractionState {
    #[serde(rename = "ready")]
    Ready,
    #[serde(rename = "text_unavailable")]
    TextUnavailable,
    #[serde(rename = "failed")]
    Failed,
    #[serde(rename = "unsupported")]
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AttachmentExtraction {
    pub state: AttachmentExtractionState,
    pub page_count: f64,
    pub char_count: f64,
    pub chunk_count: f64,
    pub truncated: bool,
    pub page_anchors: bool,
    #[serde(default)]
    #[schemars(required)]
    pub error_code: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum AttachmentSource {
    #[serde(rename = "upload")]
    Upload,
    #[serde(rename = "library")]
    Library,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Attachment {
    pub id: String,
    pub name: String,
    pub media_type: String,
    pub bytes: f64,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<AttachmentKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extraction: Option<AttachmentExtraction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<AttachmentSource>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AttachmentMeta {
    pub id: String,
    pub name: String,
    pub media_type: String,
    pub bytes: f64,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<AttachmentKind>,
    #[serde(default)]
    #[schemars(required)]
    pub extraction: Option<AttachmentExtraction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<AttachmentSource>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AttachmentStorage {
    pub objects: f64,
    pub bytes: f64,
    #[serde(default)]
    #[schemars(required)]
    pub oldest_ms: Option<f64>,
    pub limit_objects: f64,
    pub limit_bytes: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum AttachmentCapabilityValue {
    #[serde(rename = "images_allowed")]
    ImagesAllowed,
    #[serde(rename = "images_blocked")]
    ImagesBlocked,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PluginSummary {
    pub id: String,
    pub name: String,
    pub url: String,
    pub enabled: bool,
    pub connected: bool,
    pub tool_count: f64,
    #[serde(default)]
    #[schemars(required)]
    pub last_error_class: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PluginCsp {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connect_domains: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_domains: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame_domains: Option<Vec<String>>,
    #[serde(rename = "connectDomains")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connect_domains_camel: Option<Vec<String>>,
    #[serde(rename = "resourceDomains")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_domains_camel: Option<Vec<String>>,
    #[serde(rename = "frameDomains")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame_domains_camel: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PluginToolUi {
    pub resource_id: String,
    pub resource_uri: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub csp: Option<PluginCsp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permissions: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefers_border: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PluginToolAnnotations {
    #[serde(rename = "readOnlyHint")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only_hint: Option<bool>,
    #[serde(rename = "destructiveHint")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destructive_hint: Option<bool>,
    #[serde(rename = "idempotentHint")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idempotent_hint: Option<bool>,
    #[serde(rename = "openWorldHint")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_world_hint: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PluginTool {
    pub name: String,
    pub namespaced_name: String,
    pub description: String,
    pub input_schema: serde_json::Value,
    pub visibility: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui: Option<PluginToolUi>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotations: Option<PluginToolAnnotations>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PluginTools {
    pub plugin: PluginSummary,
    pub tools: Vec<PluginTool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PluginUiSession {
    pub token: String,
    pub proxy_url: String,
    pub csp: PluginCsp,
    pub permissions: Vec<String>,
    pub resource_uri: String,
    pub resource_id: String,
    pub expires_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PluginCallContent {
    pub r#type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PluginCallResult {
    pub content: Vec<PluginCallContent>,
    #[serde(rename = "structuredContent")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structured_content: Option<std::collections::BTreeMap<String, serde_json::Value>>,
    #[serde(rename = "_meta")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<std::collections::BTreeMap<String, serde_json::Value>>,
    #[serde(rename = "isError")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_error: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PluginAddInput {
    pub id: String,
    pub name: String,
    pub url: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PluginPatchInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WidgetPartUiMeta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefers_border: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub csp: Option<PluginCsp>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WidgetPart {
    pub r#type: serde_json::Value,
    pub widget_id: String,
    pub plugin_id: String,
    pub resource_uri: String,
    pub tool_call_id: String,
    pub tool_name: String,
    pub input: std::collections::BTreeMap<String, serde_json::Value>,
    pub content_text: String,
    pub structured_content: serde_json::Value,
    pub meta: std::collections::BTreeMap<String, serde_json::Value>,
    pub ui_meta: WidgetPartUiMeta,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WebEvidence {
    pub id: String,
    pub conversation_id: String,
    pub title: String,
    pub url: String,
    pub snippet: String,
    pub trust: String,
    #[serde(default)]
    #[schemars(required)]
    pub content_snapshot: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub snapshot_sha256: Option<String>,
    pub created_at_ms: f64,
    #[serde(default)]
    #[schemars(required)]
    pub fetched_at_ms: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EggsearchProviderStatus {
    pub id: String,
    pub status: String,
    pub consecutive_failures: f64,
    #[serde(default)]
    #[schemars(required)]
    pub recent_failure_class: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub recent_failure_message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum EggsearchStatusReadiness {
    #[serde(rename = "ready")]
    Ready,
    #[serde(rename = "cached")]
    Cached,
    #[serde(rename = "degraded")]
    Degraded,
    #[serde(rename = "unavailable")]
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EggsearchStatus {
    pub enabled: bool,
    pub configured: bool,
    pub message: String,
    #[serde(default)]
    #[schemars(required)]
    pub configuration_error: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub endpoint: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub server_name: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub server_version: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub protocol: Option<String>,
    pub tools: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub readiness: Option<EggsearchStatusReadiness>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_age_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_probe_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_ok_at_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub providers: Option<Vec<EggsearchProviderStatus>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_status_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum WebSearchTier {
    #[serde(rename = "standard")]
    Standard,
    #[serde(rename = "thorough")]
    Thorough,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum CodingRuntimeState {
    #[serde(rename = "unsupported")]
    Unsupported,
    #[serde(rename = "not_installed")]
    NotInstalled,
    #[serde(rename = "verifying")]
    Verifying,
    #[serde(rename = "ready")]
    Ready,
    #[serde(rename = "updating")]
    Updating,
    #[serde(rename = "error")]
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CodingRuntimeIssue {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CodingRuntimeStatus {
    pub supported: bool,
    pub setup_state: CodingRuntimeState,
    #[serde(default)]
    #[schemars(required)]
    pub helper_version: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub containerization_commit: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub kernel_version: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub initfs_version: Option<String>,
    pub image_store_ok: bool,
    pub active_helpers: f64,
    pub bytes: f64,
    #[serde(default)]
    #[schemars(required)]
    pub current: Option<String>,
    pub versions: Vec<String>,
    pub issues: Vec<CodingRuntimeIssue>,
    #[serde(default)]
    #[schemars(required)]
    pub last_error: Option<String>,
    pub os_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_reference: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_origin: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum CodingWorkspaceState {
    #[serde(rename = "creating")]
    Creating,
    #[serde(rename = "stopped")]
    Stopped,
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "error")]
    Error,
    #[serde(rename = "deleting")]
    Deleting,
    #[serde(rename = "deleted")]
    Deleted,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CodingWorkspace {
    pub id: String,
    pub title: String,
    pub state: CodingWorkspaceState,
    #[serde(default)]
    #[schemars(required)]
    pub conversation_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub runtime_version: Option<String>,
    pub bytes: f64,
    #[serde(default)]
    #[schemars(required)]
    pub bytes_measured_at_ms: Option<f64>,
    pub created_at_ms: f64,
    pub last_used_at_ms: f64,
    #[serde(default)]
    #[schemars(required)]
    pub deleted_at_ms: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub last_error: Option<String>,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CodingWorkspaceList {
    pub workspaces: Vec<CodingWorkspace>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum CodingWorkspaceFileKind {
    #[serde(rename = "file")]
    File,
    #[serde(rename = "dir")]
    Dir,
    #[serde(rename = "symlink")]
    Symlink,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CodingWorkspaceFileEntry {
    pub name: String,
    pub kind: CodingWorkspaceFileKind,
    pub bytes: f64,
    #[serde(default)]
    #[schemars(required)]
    pub modified_at_ms: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CodingWorkspaceFiles {
    pub path: String,
    pub entries: Vec<CodingWorkspaceFileEntry>,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CodingWorkspaceFilesDeleteFailure {
    pub path: String,
    pub code: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CodingWorkspaceFilesDeleteResult {
    pub deleted: Vec<String>,
    pub failed: Vec<CodingWorkspaceFilesDeleteFailure>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CodingWorkspaceStorage {
    pub live: f64,
    pub running: f64,
    pub deleted: f64,
    pub bytes: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CodingWorkspaceProbeResult {
    pub ok: bool,
    pub verified: bool,
    pub bytes: f64,
    pub duration_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CodingWorkspaceProbe {
    pub id: String,
    pub title: String,
    pub state: CodingWorkspaceState,
    #[serde(default)]
    #[schemars(required)]
    pub conversation_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub runtime_version: Option<String>,
    pub bytes: f64,
    #[serde(default)]
    #[schemars(required)]
    pub bytes_measured_at_ms: Option<f64>,
    pub created_at_ms: f64,
    pub last_used_at_ms: f64,
    #[serde(default)]
    #[schemars(required)]
    pub deleted_at_ms: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub last_error: Option<String>,
    pub active: bool,
    pub probe: CodingWorkspaceProbeResult,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CodingWorkspaceSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coding_workspace_ttl_days: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coding_max_workspaces: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coding_max_running_workspaces: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coding_idle_stop_minutes: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coding_workspace_cpus: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coding_workspace_memory_mb: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coding_workspace_home_mb: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum CodingNetworkMode {
    #[serde(rename = "allow")]
    Allow,
    #[serde(rename = "proxy")]
    Proxy,
    #[serde(rename = "offline")]
    Offline,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CodingDelegationSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coding_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coding_agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coding_network_mode: Option<CodingNetworkMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coding_proxy_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coding_turn_timeout_seconds: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coding_max_calls_per_run: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CodingImageStatus {
    #[serde(default)]
    #[schemars(required)]
    pub reference: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub digest: Option<String>,
    pub size_bytes: f64,
    pub pinned: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CodingResultPart {
    pub r#type: serde_json::Value,
    pub workspace_id: String,
    pub workspace_title: String,
    pub summary: String,
    pub summary_truncated: bool,
    pub changed_files: Vec<String>,
    #[serde(default)]
    #[schemars(required)]
    pub changed_files_total: Option<f64>,
    pub changed_files_truncated: bool,
    pub artifacts: Vec<String>,
    pub artifacts_truncated: bool,
    #[serde(default)]
    #[schemars(required)]
    pub elapsed_seconds: Option<f64>,
    pub warnings: Vec<String>,
    pub warnings_truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum CodingArtifactKind {
    #[serde(rename = "html")]
    Html,
    #[serde(rename = "image")]
    Image,
    #[serde(rename = "pdf")]
    Pdf,
    #[serde(rename = "file")]
    File,
    #[serde(rename = "archive")]
    Archive,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CodingArtifactPart {
    pub r#type: serde_json::Value,
    pub artifact_id: String,
    pub attachment_id: String,
    #[serde(default)]
    #[schemars(required)]
    pub library_asset_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub workspace_id: Option<String>,
    pub workspace_title: String,
    pub title: String,
    pub kind: CodingArtifactKind,
    pub bytes: f64,
    pub entrypoint: bool,
    pub previewable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum DocumentFormat {
    #[serde(rename = "docx")]
    Docx,
    #[serde(rename = "xlsx")]
    Xlsx,
    #[serde(rename = "pptx")]
    Pptx,
    #[serde(rename = "md")]
    Md,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DocumentPart {
    pub r#type: serde_json::Value,
    pub attachment_id: String,
    #[serde(default)]
    #[schemars(required)]
    pub library_asset_id: Option<String>,
    pub name: String,
    pub media_type: String,
    pub bytes: f64,
    pub format: DocumentFormat,
    pub title: String,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CodingPreviewGrant {
    pub url: String,
    pub origin: String,
    pub expires_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum ToolCategoryName {
    #[serde(rename = "search")]
    Search,
    #[serde(rename = "attachments")]
    Attachments,
    #[serde(rename = "memory")]
    Memory,
    #[serde(rename = "scheduling")]
    Scheduling,
    #[serde(rename = "bots")]
    Bots,
    #[serde(rename = "coding")]
    Coding,
    #[serde(rename = "documents")]
    Documents,
    #[serde(rename = "workspace")]
    Workspace,
    #[serde(rename = "browser")]
    Browser,
    #[serde(rename = "mcp")]
    Mcp,
    #[serde(rename = "plugins")]
    Plugins,
    #[serde(rename = "questions")]
    Questions,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum ToolCapabilityName {
    #[serde(rename = "read")]
    Read,
    #[serde(rename = "write")]
    Write,
    #[serde(rename = "execute")]
    Execute,
    #[serde(rename = "network")]
    Network,
    #[serde(rename = "egress")]
    Egress,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum ToolSurfaceName {
    #[serde(rename = "chat")]
    Chat,
    #[serde(rename = "scheduled")]
    Scheduled,
    #[serde(rename = "bot")]
    Bot,
    #[serde(rename = "deep_research")]
    DeepResearch,
    #[serde(rename = "agent")]
    Agent,
}

/// The advertisement tier of one catalog entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ToolTierName {
    Core,
    Discoverable,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ToolRow {
    pub id: String,
    /// The provider-facing tool and the action inside it.
    pub wire: String,
    #[serde(default)]
    #[schemars(required)]
    pub action: Option<String>,
    pub name: String,
    pub description: String,
    pub category: ToolCategoryName,
    pub capability: ToolCapabilityName,
    pub surfaces: Vec<ToolSurfaceName>,
    /// `core` is advertised in a new run's first round; everything
    /// else is loaded on request through `tool_search`.
    pub tier: ToolTierName,
    pub default_enabled: bool,
    pub enabled: bool,
    pub available: bool,
    pub effective: bool,
    #[serde(default)]
    #[schemars(required)]
    pub unavailable_reason: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub managed_by: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum McpToolState {
    #[serde(rename = "approved")]
    Approved,
    #[serde(rename = "quarantined")]
    Quarantined,
    #[serde(rename = "changed")]
    Changed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct McpServerTool {
    pub name: String,
    pub state: McpToolState,
    pub changed: bool,
    #[serde(default)]
    #[schemars(required)]
    pub approved_at_ms: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum McpServerSummaryTransport {
    #[serde(rename = "stdio")]
    Stdio,
    #[serde(rename = "http")]
    Http,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum McpServerSummaryStatus {
    #[serde(rename = "disconnected")]
    Disconnected,
    #[serde(rename = "connecting")]
    Connecting,
    #[serde(rename = "ready")]
    Ready,
    #[serde(rename = "failed")]
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct McpServerSummary {
    pub id: String,
    pub name: String,
    pub transport: McpServerSummaryTransport,
    pub enabled: bool,
    #[serde(default)]
    #[schemars(required)]
    pub command: Option<String>,
    pub args: Vec<String>,
    #[serde(default)]
    #[schemars(required)]
    pub url: Option<String>,
    pub has_env: bool,
    pub has_headers: bool,
    pub status: McpServerSummaryStatus,
    #[serde(default)]
    #[schemars(required)]
    pub last_error: Option<String>,
    pub tool_count: f64,
    pub approved_count: f64,
    pub tools: Vec<McpServerTool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct McpPayload {
    pub available: bool,
    pub enabled: bool,
    pub servers: Vec<McpServerSummary>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct McpReviewTool {
    pub name: String,
    pub description: String,
    pub input_schema: serde_json::Value,
    pub metadata_hash: String,
    pub state: McpToolState,
    #[serde(default)]
    #[schemars(required)]
    pub approved_at_ms: Option<f64>,
    pub changed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct McpReview {
    pub server_id: String,
    pub tools: Vec<McpReviewTool>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum McpServerInputTransport {
    #[serde(rename = "stdio")]
    Stdio,
    #[serde(rename = "http")]
    Http,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct McpServerInput {
    pub id: String,
    pub name: String,
    pub transport: McpServerInputTransport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<std::collections::BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headers: Option<std::collections::BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct McpServerPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<std::collections::BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headers: Option<std::collections::BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

/// The measured size of the tool surface a new chat would send,
/// beside the budget it is a goal for. Byte counts cross the contract as
/// numbers because that is how the rest of the payload reports counts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ToolSurfaceBudget {
    pub definition_bytes: f64,
    pub soft_bytes: f64,
    pub hard_bytes: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ToolList {
    pub tools: Vec<ToolRow>,
    pub effective: f64,
    pub overrides: f64,
    pub mcp: McpPayload,
    pub surface: ToolSurfaceBudget,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AppSettingsCoding {
    pub enabled: bool,
    pub runtime: CodingRuntimeStatus,
    pub coding_image: CodingImageStatus,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AppSettings {
    pub web_search_enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_search_degraded_fallback: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_search_allow_unlisted_fetch: Option<bool>,
    pub memory_enabled: bool,
    pub memory_auto_capture: bool,
    pub memory_sensitive_auto_capture: bool,
    pub web_search_max_tier: WebSearchTier,
    pub web_search_standard_deadline_seconds: f64,
    pub web_search_thorough_deadline_seconds: f64,
    pub deep_research_deadline_seconds: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_search_resolver_domains: Option<String>,
    pub web_search_subagent_enabled: bool,
    pub web_search_subagent_model: String,
    pub web_search_subagent_max_global: f64,
    pub web_search_subagent_max_per_run: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment_capabilities:
        Option<std::collections::BTreeMap<String, AttachmentCapabilityValue>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment_tools_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser_headed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser_attach_live: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser_allowed_hosts: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser_installed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser_busy: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduled_tasks_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduled_task_model_creation: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space_refresh_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_notifications_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coding: Option<AppSettingsCoding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coding_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coding_workspace_ttl_days: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coding_max_workspaces: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coding_max_running_workspaces: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coding_idle_stop_minutes: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coding_workspace_cpus: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coding_workspace_memory_mb: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coding_workspace_home_mb: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coding_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coding_agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coding_network_mode: Option<CodingNetworkMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coding_proxy_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coding_turn_timeout_seconds: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coding_max_calls_per_run: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_generation_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_generation_connection_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_generation_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tts_connection_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tts_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tts_voice: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum ScheduledTaskKind {
    #[serde(rename = "once")]
    Once,
    #[serde(rename = "hourly")]
    Hourly,
    #[serde(rename = "daily")]
    Daily,
    #[serde(rename = "weekdays")]
    Weekdays,
    #[serde(rename = "weekly")]
    Weekly,
    #[serde(rename = "monthly")]
    Monthly,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum ScheduledTaskState {
    #[serde(rename = "active")]
    Active,
    #[serde(rename = "paused")]
    Paused,
    #[serde(rename = "needs_attention")]
    NeedsAttention,
    #[serde(rename = "completed")]
    Completed,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum ScheduledTaskTrigger {
    #[serde(rename = "schedule")]
    Schedule,
    #[serde(rename = "manual")]
    Manual,
    #[serde(rename = "catch_up")]
    CatchUp,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum ScheduledTaskRunStatus {
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "completed")]
    Completed,
    #[serde(rename = "failed")]
    Failed,
    #[serde(rename = "cancelled")]
    Cancelled,
    #[serde(rename = "interrupted")]
    Interrupted,
    #[serde(rename = "skipped")]
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum ScheduledTaskNotificationMode {
    #[serde(rename = "model_decides")]
    ModelDecides,
    #[serde(rename = "always")]
    Always,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ScheduledTask {
    pub id: String,
    pub title: String,
    pub instructions: String,
    #[serde(default)]
    #[schemars(required)]
    pub conversation_id: Option<String>,
    pub schedule_kind: ScheduledTaskKind,
    pub timezone: String,
    #[serde(default)]
    #[schemars(required)]
    pub minute_of_hour: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub time_of_day_minutes: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub weekday_mask: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub day_of_month: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub once_at_ms: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub end_at_ms: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub next_run_at_ms: Option<f64>,
    pub state: ScheduledTaskState,
    #[serde(default)]
    #[schemars(required)]
    pub pause_reason: Option<String>,
    pub model_connection_id: String,
    pub model_id: String,
    pub web_search: bool,
    pub notification_mode: ScheduledTaskNotificationMode,
    pub consecutive_failures: f64,
    pub run_count: f64,
    #[serde(default)]
    #[schemars(required)]
    pub last_run_at_ms: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub last_success_at_ms: Option<f64>,
    pub created_at_ms: f64,
    pub updated_at_ms: f64,
    pub schedule_summary: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ScheduledTaskRun {
    pub id: String,
    pub task_id: String,
    pub scheduled_for_ms: f64,
    pub trigger: ScheduledTaskTrigger,
    pub status: ScheduledTaskRunStatus,
    #[serde(default)]
    #[schemars(required)]
    pub conversation_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub run_id: Option<String>,
    pub started_at_ms: f64,
    #[serde(default)]
    #[schemars(required)]
    pub finished_at_ms: Option<f64>,
    pub timezone: String,
    pub instructions_snapshot: String,
    #[serde(default)]
    #[schemars(required)]
    pub findings: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub error_code: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub error_message: Option<String>,
    pub missed_count: f64,
    pub created_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ScheduledTaskInput {
    pub title: String,
    pub instructions: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    pub schedule_kind: ScheduledTaskKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weekdays: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub day_of_month: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_minutes: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_date: Option<String>,
    pub model_connection_id: String,
    pub model_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_search: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notification_mode: Option<ScheduledTaskNotificationMode>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum ScheduledTaskPatchState {
    #[serde(rename = "active")]
    Active,
    #[serde(rename = "paused")]
    Paused,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ScheduledTaskPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_kind: Option<ScheduledTaskKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weekdays: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub day_of_month: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_minutes: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_connection_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_search: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notification_mode: Option<ScheduledTaskNotificationMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<ScheduledTaskPatchState>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum NotificationRecordKind {
    #[serde(rename = "task")]
    Task,
    #[serde(rename = "failure")]
    Failure,
    #[serde(rename = "system")]
    System,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct NotificationRecord {
    pub seq: f64,
    pub id: String,
    pub kind: NotificationRecordKind,
    #[serde(default)]
    #[schemars(required)]
    pub task_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub task_run_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub conversation_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub run_id: Option<String>,
    pub title: String,
    pub body: String,
    #[serde(default)]
    #[schemars(required)]
    pub source_url: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub dedupe_key: Option<String>,
    pub created_at_ms: f64,
    #[serde(default)]
    #[schemars(required)]
    pub read_at_ms: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub task_title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum BotState {
    #[serde(rename = "active")]
    Active,
    #[serde(rename = "paused")]
    Paused,
    #[serde(rename = "retired")]
    Retired,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum BotOnboarding {
    #[serde(rename = "pending")]
    Pending,
    #[serde(rename = "complete")]
    Complete,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum BotWakeTrigger {
    #[serde(rename = "timer")]
    Timer,
    #[serde(rename = "standing")]
    Standing,
    #[serde(rename = "task")]
    Task,
    #[serde(rename = "notification")]
    Notification,
    #[serde(rename = "owner")]
    Owner,
    #[serde(rename = "manual")]
    Manual,
    #[serde(rename = "dream")]
    Dream,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum BotWakeState {
    #[serde(rename = "queued")]
    Queued,
    #[serde(rename = "claimed")]
    Claimed,
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "completed")]
    Completed,
    #[serde(rename = "failed")]
    Failed,
    #[serde(rename = "cancelled")]
    Cancelled,
    #[serde(rename = "skipped")]
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BotWakeRecord {
    pub id: String,
    pub bot_id: String,
    pub trigger: BotWakeTrigger,
    pub reason: String,
    pub state: BotWakeState,
    pub scheduled_for_ms: f64,
    #[serde(default)]
    #[schemars(required)]
    pub claimed_at_ms: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub started_at_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heartbeat_at_ms: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub finished_at_ms: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub run_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub error_code: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub error_message: Option<String>,
    pub created_at_ms: f64,
    /// Identifies the wake this bounded retry follows.
    #[serde(default)]
    pub retry_of: Option<String>,
    /// Zero for the original wake; retries are numbered from one.
    #[serde(default)]
    pub attempt: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum BotCheckCondition {
    #[serde(rename = "nonzero")]
    Nonzero,
    #[serde(rename = "changed")]
    Changed,
    #[serde(rename = "always")]
    Always,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum BotCheckState {
    #[serde(rename = "active")]
    Active,
    #[serde(rename = "paused")]
    Paused,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum BotCheckLanguage {
    #[serde(rename = "sh")]
    Sh,
    #[serde(rename = "python")]
    Python,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum BotCheckNetwork {
    #[serde(rename = "none")]
    None,
    #[serde(rename = "nat")]
    Nat,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum BotCheckOutcome {
    #[serde(rename = "matched")]
    Matched,
    #[serde(rename = "quiet")]
    Quiet,
    #[serde(rename = "failed")]
    Failed,
    #[serde(rename = "skipped")]
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BotCheckRun {
    pub id: String,
    pub check_id: String,
    pub started_at_ms: f64,
    #[serde(default)]
    #[schemars(required)]
    pub finished_at_ms: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub exit_code: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub output_digest: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub output_excerpt: Option<String>,
    pub outcome: BotCheckOutcome,
    #[serde(default)]
    #[schemars(required)]
    pub wake_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub error_code: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BotCheck {
    pub id: String,
    pub bot_id: String,
    pub name: String,
    pub script_path: String,
    pub language: BotCheckLanguage,
    pub network: BotCheckNetwork,
    pub interval_seconds: f64,
    pub condition: BotCheckCondition,
    pub state: BotCheckState,
    #[serde(default)]
    #[schemars(required)]
    pub next_run_at_ms: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub last_run_at_ms: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub last_exit_code: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub last_output_digest: Option<String>,
    pub consecutive_failures: f64,
    pub created_at_ms: f64,
    pub updated_at_ms: f64,
    #[serde(default)]
    #[schemars(required)]
    pub script: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub last_run: Option<BotCheckRun>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BotCheckPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval_seconds: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<BotCheckCondition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<BotCheckState>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum AgentKind {
    #[serde(rename = "main")]
    Main,
    #[serde(rename = "lead")]
    Lead,
    #[serde(rename = "subagent")]
    Subagent,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum AgentLifetime {
    #[serde(rename = "persistent")]
    Persistent,
    #[serde(rename = "ephemeral")]
    Ephemeral,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum AgentState {
    #[serde(rename = "provisioning")]
    Provisioning,
    #[serde(rename = "active")]
    Active,
    #[serde(rename = "paused")]
    Paused,
    #[serde(rename = "blocked")]
    Blocked,
    #[serde(rename = "retired")]
    Retired,
    #[serde(rename = "archived")]
    Archived,
    #[serde(rename = "deleted")]
    Deleted,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AgentRecord {
    pub id: String,
    #[serde(default)]
    #[schemars(required)]
    pub bot_id: Option<String>,
    pub kind: AgentKind,
    #[serde(default)]
    #[schemars(required)]
    pub parent_agent_id: Option<String>,
    pub depth: f64,
    pub lifetime: AgentLifetime,
    pub state: AgentState,
    pub name: String,
    #[serde(default)]
    #[schemars(required)]
    pub instructions: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub conversation_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub folder_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub workspace_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub model_connection_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub model_id: Option<String>,
    pub slot_budget: f64,
    pub daily_token_budget: f64,
    #[serde(default)]
    #[schemars(required)]
    pub budget_percent: Option<f64>,
    pub created_at_ms: f64,
    pub updated_at_ms: f64,
    #[serde(default)]
    #[schemars(required)]
    pub retired_at_ms: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub archived_at_ms: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub superseded_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unread_count: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spent_tokens_today: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blockers: Option<Vec<String>>,
    pub workspace_mode: String,
    pub tools: Vec<String>,
    pub tools_mode: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AgentGrantRecord {
    pub id: String,
    pub agent_id: String,
    pub capability: String,
    #[serde(default)]
    #[schemars(required)]
    pub scope: Option<std::collections::BTreeMap<String, serde_json::Value>>,
    #[serde(default)]
    #[schemars(required)]
    pub granted_by_agent_id: Option<String>,
    pub granted_at_ms: f64,
    #[serde(default)]
    #[schemars(required)]
    pub expires_at_ms: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub revoked_at_ms: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AgentAuditEntry {
    pub id: String,
    pub agent_id: String,
    #[serde(default)]
    #[schemars(required)]
    pub group_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub run_id: Option<String>,
    pub kind: String,
    #[serde(default)]
    #[schemars(required)]
    pub capability: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub server_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub tool_id: Option<String>,
    pub outcome: String,
    #[serde(default)]
    #[schemars(required)]
    pub detail_json: Option<String>,
    pub created_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryQuarantineItem {
    pub id: String,
    pub title: String,
    pub content: String,
    pub kind: String,
    pub origin: String,
    pub status: String,
    pub confidence: f64,
    pub evidence_role: String,
    pub created_at_ms: f64,
    pub updated_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum AgentMemoryEpisodeSource {
    #[serde(rename = "task")]
    Task,
    #[serde(rename = "wake")]
    Wake,
    #[serde(rename = "chat")]
    Chat,
    #[serde(rename = "import")]
    Import,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AgentMemoryEpisode {
    pub id: String,
    pub agent_id: String,
    pub scope: MemoryScope,
    #[serde(default)]
    #[schemars(required)]
    pub folder_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub conversation_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub group_id: Option<String>,
    pub title: String,
    pub summary: String,
    pub source: AgentMemoryEpisodeSource,
    pub started_at_ms: f64,
    pub ended_at_ms: f64,
    #[serde(default)]
    #[schemars(required)]
    pub through_message_id: Option<String>,
    pub created_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AgentMemorySummaryNode {
    pub id: String,
    pub agent_id: String,
    pub scope: MemoryScope,
    #[serde(default)]
    #[schemars(required)]
    pub folder_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub parent_id: Option<String>,
    pub level: f64,
    pub title: String,
    pub summary: String,
    #[serde(default)]
    #[schemars(required)]
    pub through_message_id: Option<String>,
    pub version: f64,
    pub updated_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AgentMemoryBundle {
    pub agent_id: String,
    #[serde(default)]
    #[schemars(required)]
    pub folder_id: Option<String>,
    pub lifetime: AgentLifetime,
    pub state: AgentState,
    pub read_only: bool,
    pub memories: Vec<MemoryItem>,
    pub episodes: Vec<AgentMemoryEpisode>,
    pub nodes: Vec<AgentMemorySummaryNode>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PlaybookEvidenceRef {
    pub kind: String,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 200))]
    pub expected: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AgentPlaybook {
    pub id: String,
    pub agent_id: String,
    pub folder_id: String,
    pub name: String,
    pub goal: String,
    pub preconditions: Vec<String>,
    pub steps: Vec<String>,
    pub evidence: Vec<PlaybookEvidenceRef>,
    pub version: f64,
    pub status: String,
    pub success_count: f64,
    pub failure_count: f64,
    pub last_verified_at_ms: Option<f64>,
    pub superseded_by: Option<String>,
    pub replay_result: serde_json::Value,
    pub created_at_ms: f64,
    pub updated_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct NewAgentPlaybook {
    pub name: String,
    pub goal: String,
    pub preconditions: Vec<String>,
    pub steps: Vec<String>,
    pub evidence: Vec<PlaybookEvidenceRef>,
    pub creator_agent_id: Option<String>,
    pub run_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PlaybookAdmission {
    pub playbook: AgentPlaybook,
    pub admitted: bool,
    pub reason: String,
    pub step_coverage: f64,
    pub steps_mapped: f64,
    pub steps_unmapped: f64,
    pub steps_total: f64,
    pub first_missing_step: Option<f64>,
    pub fixture_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PlaybookRun {
    pub id: String,
    pub playbook_id: String,
    pub run_id: Option<String>,
    pub episode_id: Option<String>,
    pub outcome: String,
    pub evidence: Vec<PlaybookEvidenceRef>,
    pub created_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PlaybookPromotionProposal {
    pub id: String,
    pub playbook_id: String,
    pub from_agent_id: Option<String>,
    pub to_agent_id: Option<String>,
    pub destination: String,
    pub status: String,
    pub created_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BotMemoryMaintenance {
    pub bot_id: String,
    pub ran_at_ms: f64,
    pub items: f64,
    pub episodes: f64,
    pub nodes: f64,
    pub bytes: f64,
    pub rollups: f64,
    pub demoted_episodes: f64,
    pub demoted_nodes: f64,
    pub quota_exceeded: bool,
    pub updated_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BotMemoryPolicy {
    pub bot_id: String,
    pub quota_items: f64,
    pub quota_episodes: f64,
    pub quota_nodes: f64,
    pub quota_bytes: f64,
    pub warm_episode_days: f64,
    pub cold_episode_days: f64,
    pub updated_at_ms: f64,
    #[serde(default)]
    #[schemars(required)]
    pub last_maintenance: Option<BotMemoryMaintenance>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BotMemoryEpisode {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub source: String,
    pub retention_class: String,
    pub started_at_ms: f64,
    pub ended_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BotMemoryEpisodesResponse {
    pub episodes: Vec<BotMemoryEpisode>,
    pub counts: std::collections::BTreeMap<String, f64>,
    pub node_counts: std::collections::BTreeMap<String, f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryHarnessConfig {
    pub relevance_weight: f64,
    pub importance_weight: f64,
    pub recency_weight: f64,
    pub confidence_weight: f64,
    pub use_weight: f64,
    pub pinned_weight: f64,
    pub profile_weight: f64,
    pub owner_evidence_weight: f64,
    pub project_scope_weight: f64,
    pub candidate_limit: usize,
    pub block_bytes: usize,
    pub owner_context_bytes: usize,
    pub owner_context_items: usize,
    pub unused_retention_days: i64,
    pub consolidation_jaccard: f64,
    pub episode_rollup_threshold: i64,
    pub warm_episode_days: i64,
    pub extraction_debounce_seconds: i64,
    pub query_expansion_enabled: bool,
    pub second_pass_enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum MemoryHarnessProfileStatus {
    #[serde(rename = "default")]
    Default,
    #[serde(rename = "draft")]
    Draft,
    #[serde(rename = "candidate")]
    Candidate,
    #[serde(rename = "active")]
    Active,
    #[serde(rename = "previous")]
    Previous,
    #[serde(rename = "reverted")]
    Reverted,
    #[serde(rename = "retired")]
    Retired,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum MemoryHarnessProfileCreatedBy {
    #[serde(rename = "system")]
    System,
    #[serde(rename = "owner")]
    Owner,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum MemoryHarnessRunKind {
    #[serde(rename = "shadow")]
    Shadow,
    #[serde(rename = "canary")]
    Canary,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum MemoryHarnessRunStatus {
    #[serde(rename = "queued")]
    Queued,
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "completed")]
    Completed,
    #[serde(rename = "failed")]
    Failed,
    #[serde(rename = "reverted")]
    Reverted,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum MemoryHarnessEditDecision {
    #[serde(rename = "proposed")]
    Proposed,
    #[serde(rename = "rejected")]
    Rejected,
    #[serde(rename = "applied")]
    Applied,
    #[serde(rename = "reverted")]
    Reverted,
    #[serde(rename = "kept")]
    Kept,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum MemoryHarnessEditCanaryResult {
    #[serde(rename = "pending")]
    Pending,
    #[serde(rename = "passed")]
    Passed,
    #[serde(rename = "regressed")]
    Regressed,
    /// The production sample was too small to measure, so the canary settled
    /// without a pass or a revert.
    #[serde(rename = "unmeasured")]
    Unmeasured,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum BotMemoryProfileSource {
    #[serde(rename = "bot")]
    Bot,
    #[serde(rename = "default")]
    Default,
    /// The active overlay's canary deadline passed while its
    /// candidate was still applied, so the resolver fell back to the previous
    /// profile rather than to the default.
    #[serde(rename = "canary_unsettled")]
    CanaryUnsettled,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryHarnessProfile {
    pub id: String,
    pub name: String,
    pub version: f64,
    pub status: MemoryHarnessProfileStatus,
    pub model_key: String,
    #[serde(default)]
    #[schemars(required)]
    pub parent_profile_id: Option<String>,
    pub config_json: String,
    pub created_by: MemoryHarnessProfileCreatedBy,
    pub created_at_ms: f64,
    #[serde(default)]
    #[schemars(required)]
    pub applied_at_ms: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub canary_until_ms: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub retired_at_ms: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryHarnessRun {
    pub id: String,
    pub profile_id: String,
    #[serde(default)]
    #[schemars(required)]
    pub bot_id: Option<String>,
    pub model_key: String,
    pub kind: MemoryHarnessRunKind,
    pub window_start_ms: f64,
    pub window_end_ms: f64,
    pub metrics_json: String,
    pub cost_tokens: f64,
    pub status: MemoryHarnessRunStatus,
    pub created_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryHarnessEdit {
    pub id: String,
    #[serde(default)]
    #[schemars(required)]
    pub candidate_id: Option<String>,
    pub bot_id: String,
    #[serde(default)]
    #[schemars(required)]
    pub profile_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub previous_profile_id: Option<String>,
    pub model_key: String,
    #[serde(default)]
    #[schemars(required)]
    pub group_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub item_id: Option<String>,
    pub problem_key: String,
    pub rationale: String,
    pub predicted_outcome: String,
    #[serde(default)]
    #[schemars(required)]
    pub observed_outcome: Option<String>,
    pub evaluation_context_json: String,
    pub evidence_json: String,
    pub decision: MemoryHarnessEditDecision,
    #[serde(default)]
    #[schemars(required)]
    pub canary_result: Option<MemoryHarnessEditCanaryResult>,
    pub created_at_ms: f64,
    #[serde(default)]
    #[schemars(required)]
    pub applied_at_ms: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub settled_at_ms: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BotMemoryHarnessState {
    pub bot_id: String,
    pub enabled: bool,
    pub paused: bool,
    pub active_profile_id: String,
    #[serde(default)]
    #[schemars(required)]
    pub previous_profile_id: Option<String>,
    pub model_key: String,
    pub profile_id: String,
    pub profile_version: f64,
    pub config_hash: String,
    pub source: BotMemoryProfileSource,
    #[serde(default)]
    #[schemars(required)]
    pub fallback_reason: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub last_evaluation: Option<MemoryHarnessRun>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryHarnessLog {
    pub decisions: Vec<MemoryHarnessEdit>,
    pub limit: f64,
    pub max_bytes: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ResolvedBotMemoryProfile {
    pub bot_id: String,
    pub profile_id: String,
    pub profile_version: f64,
    pub config_hash: String,
    pub model_key: String,
    pub enabled: bool,
    pub paused: bool,
    pub source: BotMemoryProfileSource,
    #[serde(default)]
    #[schemars(required)]
    pub fallback_reason: Option<String>,
    pub config: MemoryHarnessConfig,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NewMemoryHarnessProfile {
    pub name: String,
    pub model_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_profile_id: Option<String>,
    pub config: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NewMemoryHarnessRun {
    pub profile_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PatchBotMemoryHarness {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AssignBotMemoryProfile {
    pub profile_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RetireMemoryHarnessProfileResult {
    pub retired: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ActiveAgentGroup {
    pub id: String,
    pub title: String,
    pub state: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AgentTreeNode {
    pub id: String,
    #[serde(default)]
    #[schemars(required)]
    pub bot_id: Option<String>,
    pub kind: AgentKind,
    #[serde(default)]
    #[schemars(required)]
    pub parent_agent_id: Option<String>,
    pub depth: f64,
    pub lifetime: AgentLifetime,
    pub state: AgentState,
    pub name: String,
    #[serde(default)]
    #[schemars(required)]
    pub instructions: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub conversation_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub folder_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub workspace_id: Option<String>,
    pub workspace_mode: String,
    #[serde(default)]
    #[schemars(required)]
    pub model_connection_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub model_id: Option<String>,
    pub slot_budget: f64,
    pub daily_token_budget: f64,
    #[serde(default)]
    #[schemars(required)]
    pub budget_percent: Option<f64>,
    pub created_at_ms: f64,
    pub updated_at_ms: f64,
    #[serde(default)]
    #[schemars(required)]
    pub retired_at_ms: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub archived_at_ms: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub superseded_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unread_count: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spent_tokens_today: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blockers: Option<Vec<String>>,
    pub slots_used: f64,
    pub slots_available: f64,
    #[serde(default)]
    #[schemars(required)]
    pub active_group: Option<ActiveAgentGroup>,
    pub last_activity_at_ms: f64,
    pub children: Vec<AgentTreeNode>,
    pub tools: Vec<String>,
    pub tools_mode: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AgentToolRemoval {
    pub id: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AgentToolPolicy {
    pub tools: Vec<String>,
    pub removed: Vec<AgentToolRemoval>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AgentDelegationRefusalRecord {
    pub requested_title: String,
    pub reason_code: String,
    pub detail: String,
    pub created_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AgentWorkspaceDetail {
    pub mode: String,
    #[serde(default)]
    #[schemars(required)]
    pub id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub title: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub state: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AgentDetail {
    pub agent: AgentTreeNode,
    pub groups: Vec<TaskGroupRecord>,
    pub workspace: AgentWorkspaceDetail,
    pub tool_policy: AgentToolPolicy,
    pub delegation_refusals: Vec<AgentDelegationRefusalRecord>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AgentTeamLead {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub state: String,
    #[serde(default)]
    #[schemars(required)]
    pub group_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub group_title: Option<String>,
    pub members: f64,
    pub open_items: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AgentTeamAgent {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub state: String,
    #[serde(default)]
    #[schemars(required)]
    pub parent_agent_id: Option<String>,
    pub slot_budget: f64,
    pub slots_used: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AgentTeamGroup {
    pub id: String,
    pub title: String,
    pub state: String,
    pub goal: String,
    #[serde(default)]
    #[schemars(required)]
    pub lead_agent_id: Option<String>,
    pub item_count: f64,
    pub open_items: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AgentTeam {
    pub root_agent_id: String,
    pub root_name: String,
    #[serde(default)]
    #[schemars(required)]
    pub bot_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub bot_name: Option<String>,
    pub autonomous: bool,
    pub state: String,
    pub slot_budget: f64,
    pub slots_used: f64,
    pub daily_token_budget: f64,
    pub spent_tokens_today: f64,
    pub leads: Vec<AgentTeamLead>,
    pub agents: Vec<AgentTeamAgent>,
    pub groups: Vec<AgentTeamGroup>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum AgentActivityEntryKind {
    #[serde(rename = "grant")]
    Grant,
    #[serde(rename = "revoke")]
    Revoke,
    #[serde(rename = "lifecycle")]
    Lifecycle,
    #[serde(rename = "audit")]
    Audit,
    #[serde(rename = "work")]
    Work,
    #[serde(rename = "message")]
    Message,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AgentActivityEntry {
    pub id: String,
    pub at_ms: f64,
    pub kind: AgentActivityEntryKind,
    pub summary: String,
    #[serde(default)]
    #[schemars(required)]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BotCapabilitySummaryServersItem {
    pub id: String,
    pub name: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BotCapabilitySummaryDeniedItem {
    pub capability: String,
    pub created_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BotCapabilitySummaryGrantedItem {
    pub capability: String,
    pub granted_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BotCapabilitySummary {
    pub bot_id: String,
    pub autonomous: bool,
    pub servers: Vec<BotCapabilitySummaryServersItem>,
    pub denied: Vec<BotCapabilitySummaryDeniedItem>,
    pub granted: Vec<BotCapabilitySummaryGrantedItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum NewAgentKind {
    #[serde(rename = "lead")]
    Lead,
    #[serde(rename = "subagent")]
    Subagent,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct NewAgent {
    pub parent_agent_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<NewAgentKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lifetime: Option<AgentLifetime>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot_budget: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_token_budget: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_connection_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AgentPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot_budget: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_token_budget: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_connection_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum TaskGroupState {
    #[serde(rename = "proposed")]
    Proposed,
    #[serde(rename = "active")]
    Active,
    #[serde(rename = "paused")]
    Paused,
    #[serde(rename = "blocked")]
    Blocked,
    #[serde(rename = "review")]
    Review,
    #[serde(rename = "done")]
    Done,
    #[serde(rename = "archived")]
    Archived,
    #[serde(rename = "cancelled")]
    Cancelled,
    #[serde(rename = "failed")]
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum TaskItemState {
    #[serde(rename = "proposed")]
    Proposed,
    #[serde(rename = "queued")]
    Queued,
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "blocked")]
    Blocked,
    #[serde(rename = "review")]
    Review,
    #[serde(rename = "done")]
    Done,
    #[serde(rename = "cancelled")]
    Cancelled,
    #[serde(rename = "failed")]
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TaskGroupRecord {
    pub id: String,
    pub lead_agent_id: String,
    #[serde(default)]
    #[schemars(required)]
    pub parent_group_id: Option<String>,
    pub title: String,
    pub goal: String,
    pub state: TaskGroupState,
    pub priority: f64,
    pub budget_tokens: f64,
    pub spent_tokens: f64,
    #[serde(default)]
    #[schemars(required)]
    pub deadline_ms: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub repurposed_from_group_id: Option<String>,
    pub created_at_ms: f64,
    pub updated_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct NewTaskGroup {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub lead_agent_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_group_id: Option<String>,
    pub title: String,
    pub goal: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget_tokens: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline_ms: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TaskGroupPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget_tokens: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline_ms: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum TaskItemRecordVerification {
    #[serde(rename = "unverified")]
    Unverified,
    #[serde(rename = "verified")]
    Verified,
    #[serde(rename = "rejected")]
    Rejected,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TaskItemRecord {
    pub id: String,
    pub group_id: String,
    #[serde(default)]
    #[schemars(required)]
    pub parent_item_id: Option<String>,
    pub title: String,
    pub goal: String,
    pub acceptance: String,
    pub state: TaskItemState,
    #[serde(default)]
    #[schemars(required)]
    pub assignee_agent_id: Option<String>,
    pub budget_tokens: f64,
    #[serde(default)]
    #[schemars(required)]
    pub budget_percent: Option<f64>,
    pub spent_tokens: f64,
    #[serde(default)]
    #[schemars(required)]
    pub deadline_ms: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub result_json: Option<String>,
    pub verification: TaskItemRecordVerification,
    #[serde(default)]
    #[schemars(required)]
    pub verified_by_agent_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub blocked_reason: Option<String>,
    pub attempts: f64,
    pub created_at_ms: f64,
    pub updated_at_ms: f64,
    #[serde(default)]
    #[schemars(required)]
    pub verified_at_ms: Option<f64>,
    pub waived_by_owner: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct NewTaskItem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_item_id: Option<String>,
    pub title: String,
    pub goal: String,
    pub acceptance: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee_agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget_tokens: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline_ms: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TaskItemPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acceptance: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<TaskItemState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee_agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget_tokens: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_json: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AgentTaskEvent {
    pub id: String,
    pub group_id: String,
    #[serde(default)]
    #[schemars(required)]
    pub item_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub agent_id: Option<String>,
    pub kind: String,
    pub body: String,
    #[serde(default)]
    #[schemars(required)]
    pub run_id: Option<String>,
    pub created_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TaskGroupRollup {
    pub total_items: f64,
    pub done_items: f64,
    pub blocked_items: f64,
    pub active_items: f64,
    pub spent_tokens: f64,
    pub budget_tokens: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TaskGroupDetail {
    pub group: TaskGroupRecord,
    pub items: Vec<TaskItemRecord>,
    pub events: Vec<AgentTaskEvent>,
    pub rollup: TaskGroupRollup,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AgentUsageRollup {
    pub root_agent_id: String,
    pub day: String,
    pub input_tokens: f64,
    pub output_tokens: f64,
    pub cached_tokens: f64,
    pub calls: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AgentNoteRecord {
    pub id: String,
    pub author_agent_id: String,
    pub subject_agent_id: String,
    pub body: String,
    pub tags: String,
    pub created_at_ms: f64,
    pub updated_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum BlackboardEntryRecordKind {
    #[serde(rename = "finding")]
    Finding,
    #[serde(rename = "claim")]
    Claim,
    #[serde(rename = "decision")]
    Decision,
    #[serde(rename = "question")]
    Question,
    #[serde(rename = "artifact")]
    Artifact,
    #[serde(rename = "status")]
    Status,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum BlackboardEntryRecordStatus {
    #[serde(rename = "open")]
    Open,
    #[serde(rename = "resolved")]
    Resolved,
    #[serde(rename = "superseded")]
    Superseded,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BlackboardEntryRecord {
    pub id: String,
    pub group_id: String,
    pub author_agent_id: String,
    pub kind: BlackboardEntryRecordKind,
    pub title: String,
    pub body: String,
    pub tags: String,
    pub status: BlackboardEntryRecordStatus,
    pub created_at_ms: f64,
    pub updated_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct OwnerQueueItem {
    pub id: String,
    pub kind: String,
    #[serde(default)]
    #[schemars(required)]
    pub group_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub group_title: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub item_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub agent_id: Option<String>,
    pub reason: String,
    pub created_at_ms: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capability: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_updated_at_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum OwnerLifecycleAction {
    #[serde(rename = "pause")]
    Pause,
    #[serde(rename = "resume")]
    Resume,
    #[serde(rename = "activate")]
    Activate,
    #[serde(rename = "archive")]
    Archive,
    #[serde(rename = "restore")]
    Restore,
    #[serde(rename = "delete")]
    Delete,
    #[serde(rename = "repurpose")]
    Repurpose,
    #[serde(rename = "supersede")]
    Supersede,
    #[serde(rename = "move")]
    Move,
    #[serde(rename = "budget")]
    Budget,
    #[serde(rename = "slots")]
    Slots,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct OwnerLifecycleRequest {
    pub action: OwnerLifecycleAction,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_goal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget_percent: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot_budget: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_parent_agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_group_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AgentMessageRecord {
    pub id: String,
    pub from_agent_id: String,
    pub to_agent_id: String,
    #[serde(default)]
    #[schemars(required)]
    pub group_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub item_id: Option<String>,
    pub kind: String,
    pub body: String,
    pub status: String,
    pub created_at_ms: f64,
    #[serde(default)]
    #[schemars(required)]
    pub read_at_ms: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub answered_at_ms: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CutRequest {
    pub root_agent_id: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CutPlanRequest {
    pub request_message_id: String,
    pub plan: String,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum CutDecisionRequestDecision {
    #[serde(rename = "approve")]
    Approve,
    #[serde(rename = "force")]
    Force,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CutDecisionRequest {
    pub root_agent_id: String,
    pub request_message_id: String,
    pub decision: CutDecisionRequestDecision,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_agent_ids: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AgentLifecycleResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<TaskGroupRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<TaskItemRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deleted: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CreateAgentNote {
    pub author_agent_id: String,
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct UpdateAgentNote {
    pub actor_agent_id: String,
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CreateBlackboardEntry {
    pub author_agent_id: String,
    pub kind: serde_json::Value,
    pub title: String,
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct UpdateBlackboardEntry {
    pub actor_agent_id: String,
    pub kind: serde_json::Value,
    pub title: String,
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<String>,
    pub status: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BotRecord {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub color: String,
    pub conversation_id: String,
    pub folder_id: String,
    pub owner_context_enabled: bool,
    #[serde(default)]
    #[schemars(required)]
    pub instructions: Option<String>,
    pub onboarding: BotOnboarding,
    pub state: BotState,
    #[serde(default)]
    #[schemars(required)]
    pub pause_reason: Option<String>,
    pub created_at_ms: f64,
    pub updated_at_ms: f64,
    #[serde(default)]
    #[schemars(required)]
    pub retired_at_ms: Option<f64>,
    pub unread_count: f64,
    #[serde(default)]
    #[schemars(required)]
    pub last_activity_at_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_token_budget: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temp_budget_extra: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temp_budget_until_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage_today: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowance_today: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining_today: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget_paused: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_wake_at_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wake_cap_per_day: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wakes_today: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wake_running: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle_wake_streak: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<std::collections::BTreeMap<String, serde_json::Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuity_version: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dream_hour: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_dream_at_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary_version: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary_updated_at_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary_through_message_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unmetered_today: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_work_tokens_today: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_work_calls_today: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_connection_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_problem: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running_work: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_question: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BotContinuity {
    pub bot_id: String,
    #[serde(default)]
    #[schemars(required)]
    pub continuity: Option<String>,
    pub continuity_version: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_continuity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_continuity_at_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuity_refusals: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub last_dream_at_ms: Option<f64>,
    pub dream_hour: f64,
    pub summary_version: f64,
    #[serde(default)]
    #[schemars(required)]
    pub summary_updated_at_ms: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub summary_through_message_id: Option<String>,
}

/// Every section name the bot context composition can emit.
///
/// This list is the contract, and the server builds its sections
/// from these variants, so a section the composition can render is always a
/// section a client can name. `team` (the root agent's own tree), `episodes`
/// (the hot/warm episode tail) and `harness_development` (the decision log)
/// were emitted before the contract covered them.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
pub enum BotContextSectionName {
    #[serde(rename = "summary")]
    Summary,
    #[serde(rename = "continuity")]
    Continuity,
    #[serde(rename = "outcomes")]
    Outcomes,
    #[serde(rename = "team")]
    Team,
    #[serde(rename = "bot_memory")]
    BotMemory,
    #[serde(rename = "episodes")]
    Episodes,
    #[serde(rename = "owner_context")]
    OwnerContext,
    #[serde(rename = "procedures")]
    Procedures,
    #[serde(rename = "harness_development")]
    HarnessDevelopment,
    #[serde(rename = "tail")]
    Tail,
}

impl BotContextSectionName {
    /// The exact name this section carries on the wire.
    ///
    /// The serde rename and this list are the same contract; a caller that
    /// needs the wire string (a report, a map key) reads it from here rather
    /// than repeating the literal.
    pub fn wire_name(self) -> &'static str {
        match self {
            Self::Summary => "summary",
            Self::Continuity => "continuity",
            Self::Outcomes => "outcomes",
            Self::Team => "team",
            Self::BotMemory => "bot_memory",
            Self::Episodes => "episodes",
            Self::OwnerContext => "owner_context",
            Self::Procedures => "procedures",
            Self::HarnessDevelopment => "harness_development",
            Self::Tail => "tail",
        }
    }
}

impl std::fmt::Display for BotContextSectionName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.wire_name())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BotContextSection {
    pub section: BotContextSectionName,
    pub bytes: f64,
    pub cap_bytes: f64,
    pub truncated: bool,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum BotContextPreviewContextProfile {
    #[serde(rename = "chat")]
    Chat,
    #[serde(rename = "wake")]
    Wake,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
pub enum BotContextMemoryChannel {
    #[serde(rename = "bot")]
    Bot,
    #[serde(rename = "owner")]
    Owner,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BotContextPreviewMemoryItemsItem {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub channel: BotContextMemoryChannel,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BotContextPreview {
    pub bot_id: String,
    pub context_profile: BotContextPreviewContextProfile,
    pub total_bytes: f64,
    pub budget_bytes: f64,
    pub sections: Vec<BotContextSection>,
    #[serde(default)]
    #[schemars(required)]
    pub summary_version: Option<f64>,
    pub continuity_version: f64,
    pub memory_items: Vec<BotContextPreviewMemoryItemsItem>,
    pub tail_messages: f64,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
pub enum ConversationContextMeasure {
    #[serde(rename = "composed")]
    Composed,
    #[serde(rename = "assembled")]
    Assembled,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
pub enum ConversationContextSource {
    #[serde(rename = "last_run")]
    LastRun,
    #[serde(rename = "unavailable")]
    Unavailable,
}

/// What the next run would actually send, never the stored bytes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ConversationContext {
    pub conversation_id: String,
    pub branch_id: String,
    pub measure: ConversationContextMeasure,
    pub source: ConversationContextSource,
    pub bytes: f64,
    pub cap_bytes: f64,
    pub max_message_bytes: f64,
    #[serde(default)]
    pub summary_version: Option<f64>,
    #[serde(default)]
    pub summary_through_message_id: Option<String>,
    pub live_messages: f64,
    pub archived_messages: f64,
    #[serde(default)]
    pub background_branch_id: Option<String>,
    pub background_messages: f64,
    #[serde(default)]
    pub dream: Option<ConversationDreamState>,
}

/// The durable dream failure state the owner surfaces read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ConversationDreamState {
    pub consecutive_failures: f64,
    pub paused: bool,
    #[serde(default)]
    pub paused_until_ms: Option<f64>,
    #[serde(default)]
    pub notice_at_ms: Option<f64>,
}

/// The read-only archived transcript of one branch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ArchivedTranscript {
    pub conversation_id: String,
    pub branch_id: String,
    pub messages: Vec<ArchivedMessage>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ArchivedMessage {
    pub id: String,
    pub role: String,
    pub content_json: String,
    pub created_at_ms: f64,
    pub archived_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BotPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_token_budget: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temp_budget_extra: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wake_cap_per_day: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dream_hour: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_connection_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_context_enabled: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BotMcpAvailableTool {
    pub server_id: String,
    pub server_name: String,
    pub tool_name: String,
    pub metadata_hash: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BotMcpToolGrant {
    pub id: String,
    pub bot_id: String,
    pub server_id: String,
    pub tool_name: String,
    pub metadata_hash: String,
    pub granted_at_ms: f64,
    #[serde(default)]
    #[schemars(required)]
    pub revoked_at_ms: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BotMcpApproval {
    pub id: String,
    pub bot_id: String,
    pub server_id: String,
    pub tool_name: String,
    pub metadata_hash: String,
    pub arguments: std::collections::BTreeMap<String, serde_json::Value>,
    pub arguments_hash: String,
    pub requesting_run_id: String,
    pub status: String,
    pub created_at_ms: f64,
    pub expires_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum BotMcpAuditDecision {
    #[serde(rename = "allowed")]
    Allowed,
    #[serde(rename = "denied")]
    Denied,
    #[serde(rename = "expired")]
    Expired,
    #[serde(rename = "revoked")]
    Revoked,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BotMcpAudit {
    pub id: f64,
    pub bot_id: String,
    pub capability: String,
    #[serde(default)]
    #[schemars(required)]
    pub server_id: Option<String>,
    pub tool_name: String,
    #[serde(default)]
    #[schemars(required)]
    pub arguments_hash: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub run_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub approval_id: Option<String>,
    pub decision: BotMcpAuditDecision,
    pub reason: String,
    pub created_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BotMcpCapabilities {
    pub capabilities_paused: bool,
    pub global_mcp_enabled: bool,
    pub actions_today: f64,
    pub actions_per_local_day: f64,
    pub available_tools: Vec<BotMcpAvailableTool>,
    pub grants: Vec<BotMcpToolGrant>,
    pub pending_approvals: Vec<BotMcpApproval>,
    pub audit: Vec<BotMcpAudit>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BotMcpExecution {
    pub status: serde_json::Value,
    pub server_id: String,
    pub tool_name: String,
    pub requesting_run_id: String,
    pub content_text: String,
    pub structured: serde_json::Value,
    pub truncated: bool,
    pub is_error: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BotUsageDay {
    pub day: String,
    pub input_tokens: f64,
    pub output_tokens: f64,
    pub cached_tokens: f64,
    pub model_calls: f64,
    pub unmetered_calls: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ResearchAudit {
    pub claims_checked: f64,
    pub claims_flagged: f64,
    pub unknown_citations: f64,
    pub uncited_paragraphs: f64,
    pub numeric_mismatches: f64,
    pub passed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issues: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ResearchPaperExport {
    pub format: String,
    pub attachment_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    pub bytes: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum ResearchPaperVerification {
    #[serde(rename = "verified")]
    Verified,
    #[serde(rename = "draft")]
    Draft,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ResearchPaper {
    pub attachment_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    pub bytes: f64,
    pub title: String,
    pub cited_sources: f64,
    pub source_count: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification: Option<ResearchPaperVerification>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audit: Option<ResearchAudit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exports: Option<Vec<ResearchPaperExport>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BundleClaim {
    pub text: String,
    pub source_ids: Vec<String>,
    pub confidence: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflicts: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BundleSource {
    pub id: String,
    pub title: String,
    pub url: String,
    pub role: String,
    pub authority: String,
    pub confidence: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relevance: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excerpt: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BundleCoverage {
    pub aspect: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ResearchBundlePart {
    pub r#type: serde_json::Value,
    pub bundle_id: String,
    pub question: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect: Option<String>,
    pub tier: String,
    pub summary: String,
    pub claims: Vec<BundleClaim>,
    pub sources: Vec<BundleSource>,
    pub coverage: Vec<BundleCoverage>,
    pub gaps: Vec<String>,
    pub source_count: f64,
    pub elapsed_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WorkEvent {
    pub phase: String,
    pub label: String,
    pub at_ms: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WorkTrace {
    pub duration_ms: f64,
    pub reasoning: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_truncated: Option<bool>,
    pub events: Vec<WorkEvent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub events_truncated: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum MemoryScope {
    #[serde(rename = "global")]
    Global,
    #[serde(rename = "project")]
    Project,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum MemoryKind {
    #[serde(rename = "profile")]
    Profile,
    #[serde(rename = "preference")]
    Preference,
    #[serde(rename = "fact")]
    Fact,
    #[serde(rename = "relationship")]
    Relationship,
    #[serde(rename = "goal")]
    Goal,
    #[serde(rename = "decision")]
    Decision,
    #[serde(rename = "constraint")]
    Constraint,
    #[serde(rename = "other")]
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum MemorySensitivity {
    #[serde(rename = "normal")]
    Normal,
    #[serde(rename = "sensitive")]
    Sensitive,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum MemoryOrigin {
    #[serde(rename = "manual")]
    Manual,
    #[serde(rename = "explicit")]
    Explicit,
    #[serde(rename = "import")]
    Import,
    #[serde(rename = "inferred")]
    Inferred,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum MemoryStatus {
    #[serde(rename = "active")]
    Active,
    #[serde(rename = "superseded")]
    Superseded,
    #[serde(rename = "quarantined")]
    Quarantined,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum MemoryListStatus {
    #[serde(rename = "active")]
    Active,
    #[serde(rename = "superseded")]
    Superseded,
    #[serde(rename = "quarantined")]
    Quarantined,
    #[serde(rename = "cold")]
    Cold,
    #[serde(rename = "all")]
    All,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum MemorySupersededReason {
    #[serde(rename = "contradicted")]
    Contradicted,
    #[serde(rename = "duplicate")]
    Duplicate,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum MemoryEvidenceRole {
    #[serde(rename = "owner")]
    Owner,
    #[serde(rename = "assistant")]
    Assistant,
    #[serde(rename = "mixed")]
    Mixed,
    #[serde(rename = "unknown")]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum MemoryJobState {
    #[serde(rename = "queued")]
    Queued,
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "failed")]
    Failed,
    #[serde(rename = "done")]
    Done,
    #[serde(rename = "cancelled")]
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryJobCounts(pub std::collections::BTreeMap<MemoryJobState, f64>);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryMaintenanceCounts {
    pub scope: MemoryScope,
    #[serde(default)]
    #[schemars(required)]
    pub folder_id: Option<String>,
    pub queued: f64,
    pub running: f64,
    pub done: f64,
    pub failed: f64,
    #[serde(default)]
    #[schemars(required)]
    pub last_completed_at_ms: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryHealthStatusCounts {
    pub active: f64,
    pub cold: f64,
    pub superseded: f64,
    pub quarantined: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryHealthArtifactCounts {
    pub facts: f64,
    pub episodes: f64,
    pub summaries: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryHealthProtectedCounts {
    pub pinned: f64,
    pub profile: f64,
    pub user_edited: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryHealthMaintenanceRun {
    pub kind: String,
    #[serde(default)]
    #[schemars(required)]
    pub finished_at_ms: Option<f64>,
    pub counts: std::collections::BTreeMap<String, f64>,
    #[serde(default)]
    #[schemars(required)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryHealth {
    pub scope: MemoryScope,
    #[serde(default)]
    #[schemars(required)]
    pub folder_id: Option<String>,
    pub status_counts: MemoryHealthStatusCounts,
    pub artifact_counts: MemoryHealthArtifactCounts,
    pub protected_counts: MemoryHealthProtectedCounts,
    #[serde(default)]
    #[schemars(required)]
    pub oldest_active_at_ms: Option<f64>,
    pub dirty_awareness_scopes: f64,
    #[serde(default)]
    #[schemars(required)]
    pub last_maintenance_run: Option<MemoryHealthMaintenanceRun>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryStatusOverview {
    pub memory_enabled: bool,
    pub auto_capture: bool,
    pub sensitive_auto_capture: bool,
    pub global_items: f64,
    pub project_items: f64,
    pub jobs: MemoryJobCounts,
    pub maintenance: Vec<MemoryMaintenanceCounts>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health: Option<MemoryHealth>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryItem {
    pub id: String,
    pub scope: MemoryScope,
    #[serde(default)]
    #[schemars(required)]
    pub folder_id: Option<String>,
    pub kind: MemoryKind,
    pub title: String,
    pub content: String,
    pub retrieval_keys: String,
    pub confidence: f64,
    pub importance: f64,
    pub sensitivity: MemorySensitivity,
    pub pinned: bool,
    pub origin: MemoryOrigin,
    pub status: MemoryStatus,
    pub cold: bool,
    #[serde(default)]
    #[schemars(required)]
    pub cold_at_ms: Option<f64>,
    pub valid_from_ms: f64,
    #[serde(default)]
    #[schemars(required)]
    pub valid_to_ms: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub superseded_by: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub source_conversation_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub source_message_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub source_run_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub source_label: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub source_excerpt: Option<String>,
    pub evidence_role: MemoryEvidenceRole,
    pub entities: Vec<String>,
    pub created_at_ms: f64,
    pub updated_at_ms: f64,
    #[serde(default)]
    #[schemars(required)]
    pub last_used_at_ms: Option<f64>,
    pub use_count: f64,
    pub user_edited: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum MemoryListEntrySupersededReason {
    #[serde(rename = "contradicted")]
    Contradicted,
    #[serde(rename = "duplicate")]
    Duplicate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryListEntry {
    pub id: String,
    pub scope: MemoryScope,
    #[serde(default)]
    #[schemars(required)]
    pub folder_id: Option<String>,
    pub kind: MemoryKind,
    pub title: String,
    pub content: String,
    pub retrieval_keys: String,
    pub confidence: f64,
    pub importance: f64,
    pub sensitivity: MemorySensitivity,
    pub pinned: bool,
    pub origin: MemoryOrigin,
    pub status: MemoryStatus,
    pub cold: bool,
    #[serde(default)]
    #[schemars(required)]
    pub cold_at_ms: Option<f64>,
    pub valid_from_ms: f64,
    #[serde(default)]
    #[schemars(required)]
    pub valid_to_ms: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub superseded_by: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub source_conversation_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub source_message_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub source_run_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub source_label: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub source_excerpt: Option<String>,
    pub evidence_role: MemoryEvidenceRole,
    pub entities: Vec<String>,
    pub created_at_ms: f64,
    pub updated_at_ms: f64,
    #[serde(default)]
    #[schemars(required)]
    pub last_used_at_ms: Option<f64>,
    pub use_count: f64,
    pub user_edited: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_reason: Option<MemoryListEntrySupersededReason>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MemorySummaryRecord {
    pub summary: String,
    pub updated_at_ms: f64,
    #[serde(default)]
    #[schemars(required)]
    pub previous_summary: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub previous_updated_at_ms: Option<f64>,
    pub rejected_updates: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub through_message_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_version: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MemorySummariesOverview {
    pub scope: MemoryScope,
    #[serde(default)]
    #[schemars(required)]
    pub folder_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub project_summary: Option<MemorySummaryRecord>,
    pub conversation_summaries: Vec<MemorySummaryRecord>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryConsolidateResult {
    pub job_id: String,
    pub state: MemoryJobState,
    pub scope: MemoryScope,
    #[serde(default)]
    #[schemars(required)]
    pub folder_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum MemorySourceKind {
    #[serde(rename = "profile")]
    Profile,
    #[serde(rename = "preference")]
    Preference,
    #[serde(rename = "fact")]
    Fact,
    #[serde(rename = "relationship")]
    Relationship,
    #[serde(rename = "goal")]
    Goal,
    #[serde(rename = "decision")]
    Decision,
    #[serde(rename = "constraint")]
    Constraint,
    #[serde(rename = "other")]
    Other,
    #[serde(rename = "summary")]
    Summary,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum MemorySourceScope {
    #[serde(rename = "global")]
    Global,
    #[serde(rename = "project")]
    Project,
    #[serde(rename = "conversation")]
    Conversation,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MemorySourceRef {
    pub id: String,
    pub title: String,
    pub kind: MemorySourceKind,
    pub scope: MemorySourceScope,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryInput {
    pub scope: MemoryScope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_id: Option<String>,
    pub kind: MemoryKind,
    pub title: String,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retrieval_keys: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub importance: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sensitivity: Option<MemorySensitivity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<MemoryOrigin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entities: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_conversation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_message_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_run_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_excerpt: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<MemoryKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retrieval_keys: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub importance: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sensitivity: Option<MemorySensitivity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entities: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cold: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryListQuery {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub q: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<MemoryScope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<MemoryListStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cold: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryClearResult {
    pub cleared: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryRebuildResult {
    pub rebuilt: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PortableBundle {
    pub format_version: f64,
    pub sha256: String,
    pub data: std::collections::BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Run {
    pub id: String,
    pub conversation_id: String,
    pub branch_id: String,
    #[serde(default)]
    #[schemars(required)]
    pub parent_message_id: Option<String>,
    pub model_connection_id: String,
    pub model_id: String,
    pub status: crate::RunStatus,
    pub last_sequence: f64,
    pub partial_text: String,
    pub partial_reasoning: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions_snapshot: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_instructions_snapshot: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_level: Option<String>,
    pub created_at_ms: f64,
    pub updated_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ImportPreviewCounts {
    pub conversations: f64,
    pub branches: f64,
    pub messages: f64,
    pub runs: f64,
    pub existing_id_conflicts: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bots: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agents: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leads: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagents: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_messages: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_notes: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blackboard_entries: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_groups: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_items: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unowned_agents: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived_ephemeral: Option<f64>,
    /// Local Ops conversation summaries carried by a format 11 bundle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summaries: Option<f64>,
    /// Local Ops archived-message markers carried by a format 11 bundle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived_messages: Option<f64>,
    /// Local Ops markers left live because no valid summary accompanied
    /// them. The import still succeeds and the conversation stays whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ignored_archived_messages: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PatchConversation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_web_search: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_ui: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_plugins: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_enabled: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct QuestionOption {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PendingQuestion {
    pub id: String,
    pub prompt: String,
    pub options: Vec<QuestionOption>,
    pub allow_freeform: bool,
    pub allow_skip: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct QuestionAnswer {
    pub question_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub option_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    pub skipped: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct QuestionSet {
    pub id: String,
    pub run_id: String,
    pub conversation_id: String,
    pub questions: Vec<PendingQuestion>,
    pub created_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LatestMessage {
    pub id: String,
    pub role: String,
    pub text: String,
    pub created_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ConversationMessage {
    pub id: String,
    pub role: String,
    pub text: String,
    pub created_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum MemoryProposalAction {
    #[serde(rename = "supersede")]
    Supersede,
    #[serde(rename = "merge")]
    Merge,
    #[serde(rename = "promote")]
    Promote,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum MemoryProposalStatus {
    #[serde(rename = "pending")]
    Pending,
    #[serde(rename = "applied")]
    Applied,
    #[serde(rename = "rejected")]
    Rejected,
    #[serde(rename = "expired")]
    Expired,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryProposal {
    pub id: String,
    pub bot_id: String,
    pub folder_id: String,
    pub action: MemoryProposalAction,
    #[serde(default)]
    #[schemars(required)]
    pub target_memory_id: Option<String>,
    pub title: String,
    pub content: String,
    pub kind: String,
    pub retrieval_keys: String,
    pub entities: Vec<String>,
    pub importance: f64,
    pub confidence: f64,
    pub evidence_quote: String,
    #[serde(default)]
    #[schemars(required)]
    pub evidence_message_id: Option<String>,
    pub evidence_role: String,
    pub rationale: String,
    pub requires_owner: bool,
    pub status: MemoryProposalStatus,
    pub created_at_ms: f64,
    #[serde(default)]
    #[schemars(required)]
    pub resolved_at_ms: Option<f64>,
    #[serde(default)]
    #[schemars(required)]
    pub resolution_note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_status: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryProposalList {
    pub pending: f64,
    pub proposals: Vec<MemoryProposal>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum LibraryKind {
    #[serde(rename = "image")]
    Image,
    #[serde(rename = "pdf")]
    Pdf,
    #[serde(rename = "document")]
    Document,
    #[serde(rename = "spreadsheet")]
    Spreadsheet,
    #[serde(rename = "presentation")]
    Presentation,
    #[serde(rename = "text")]
    Text,
    #[serde(rename = "other")]
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum LibraryOrigin {
    #[serde(rename = "uploaded")]
    Uploaded,
    #[serde(rename = "generated")]
    Generated,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LibraryAsset {
    pub id: String,
    pub attachment_id: String,
    pub origin: LibraryOrigin,
    pub kind: LibraryKind,
    pub title: String,
    #[serde(default)]
    #[schemars(required)]
    pub source_conversation_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub source_conversation_title: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub source_message_id: Option<String>,
    #[serde(default)]
    #[schemars(required)]
    pub source_run_id: Option<String>,
    pub favorite: bool,
    pub saved_at_ms: f64,
    #[serde(default)]
    #[schemars(required)]
    pub deleted_at_ms: Option<f64>,
    pub name: String,
    pub media_type: String,
    pub bytes: f64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LibraryStorage {
    pub library_bytes: f64,
    pub trash_bytes: f64,
    pub library_objects: f64,
    pub store_bytes: f64,
    pub store_objects: f64,
    pub limit_bytes: f64,
    pub limit_objects: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LibraryQuery {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<LibraryKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<LibraryOrigin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favorite: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trashed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LibraryPurgeResult {
    pub purged: bool,
    pub freed_bytes: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LibraryTrashResult {
    pub purged: f64,
    pub freed_bytes: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PetRecordAtlas {
    pub columns: f64,
    pub rows: f64,
    pub cell_width: f64,
    pub cell_height: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PetRecord {
    pub id: String,
    pub name: String,
    pub description: String,
    pub sprite_version_number: f64,
    pub atlas: PetRecordAtlas,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Page {
    pub id: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    pub title: String,
    pub body_md: String,
    pub revision: i64,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    #[serde(default)]
    pub archived_at_ms: Option<i64>,
    pub auto_apply: bool,
    #[serde(default)]
    #[schemars(required)]
    pub last_refresh_at_ms: Option<i64>,
    #[serde(default)]
    #[schemars(required)]
    pub last_refresh_outcome: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PageSummary {
    pub id: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    pub title: String,
    pub revision: i64,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    #[serde(default)]
    pub archived_at_ms: Option<i64>,
    pub auto_apply: bool,
    #[serde(default)]
    #[schemars(required)]
    pub last_refresh_at_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PageRevision {
    pub page_id: String,
    pub revision: i64,
    pub title: String,
    pub body_md: String,
    pub author_kind: String,
    #[serde(default)]
    pub author_id: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub source_run_id: Option<String>,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PageAsset {
    pub page_id: String,
    pub attachment_id: String,
    pub position: i64,
    #[serde(default)]
    pub caption: Option<String>,
    pub created_at_ms: i64,
    /// The display name of the referenced file. A page can only reference a
    /// Library file, so this is null when the attachment is not one.
    #[serde(default)]
    #[schemars(required)]
    pub name: Option<String>,
    /// The media type of the referenced file, on the same terms as `name`.
    #[serde(default)]
    #[schemars(required)]
    pub media_type: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PageDetail {
    #[serde(flatten)]
    pub page: Page,
    pub path: Vec<PageSummary>,
    pub assets: Vec<PageAsset>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PageChatSummary {
    pub id: String,
    pub title: String,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PageSource {
    pub page_id: String,
    pub kind: String,
    #[serde(rename = "ref")]
    pub reference: String,
    #[serde(default)]
    #[schemars(required)]
    pub label: Option<String>,
    pub added_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PageProposal {
    pub id: String,
    pub page_id: String,
    pub base_revision: i64,
    pub title: String,
    pub body_md: String,
    #[serde(default)]
    #[schemars(required)]
    pub rationale: Option<String>,
    pub status: String,
    #[serde(default)]
    #[schemars(required)]
    pub created_by_run_id: Option<String>,
    pub created_at_ms: i64,
    #[serde(default)]
    #[schemars(required)]
    pub decided_at_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddPageSourceInput {
    pub kind: String,
    #[serde(rename = "ref")]
    pub reference: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ApplyPageProposalInput {
    pub expected_revision: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PageProposalApplyResult {
    pub revision: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PageProposalRejectResult {
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PageRefreshResult {
    pub status: String,
    pub run_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PageScheduleResult {
    pub task_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PageRefreshInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_connection_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PageScheduleInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_connection_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PageListQuery {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CreatePageInput {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_md: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct UpdatePageInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_md: Option<String>,
    #[serde(default, deserialize_with = "deserialize_page_parent_update")]
    pub parent_id: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_apply: Option<bool>,
    pub expected_revision: i64,
}

fn deserialize_page_parent_update<'de, D>(
    deserializer: D,
) -> Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer).map(Some)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RestorePageRevisionInput {
    pub expected_revision: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AttachPageAssetInput {
    pub attachment_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
}

/// The authenticated account as the client sees it. The password hash
/// and the session token never appear in a response body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AuthAccount {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub role: String,
    /// Effective permissions of this account's role, resolved from the control plane.
    pub permissions: Vec<String>,
    pub must_change_password: bool,
}

/// The session that a login, a "me" read or a password change returns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AuthSession {
    pub account: AuthAccount,
    pub expires_at_ms: i64,
}

/// The login form payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

/// The forced and voluntary password change payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PasswordChangeRequest {
    pub current_password: String,
    pub new_password: String,
}

/// The logout result. "revoked" is false when the caller had no live
/// session to revoke.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LogoutResponse {
    pub revoked: bool,
}

/// One capability row in a bot's policy. "mode" is the owner's
/// decision for that capability; "allow_available" says whether the owner
/// may choose "allow" for it at all.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CapabilityPolicyEntry {
    pub capability: String,
    pub capability_class: String,
    pub granted: bool,
    pub mode: String,
    pub allow_available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_disabled_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at_ms: Option<i64>,
}

/// The whole policy of one bot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CapabilityPolicy {
    pub bot_id: String,
    pub capabilities: Vec<CapabilityPolicyEntry>,
}

/// The payload of a policy mode change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SetCapabilityPolicyRequest {
    pub capability: String,
    pub mode: String,
}

/// One work item in the owner's bounded, subtree-scoped queue. The row
/// joins the existing task tables; it stores nothing of its own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct OwnerWorkItem {
    pub id: String,
    pub title: String,
    pub goal_summary: String,
    pub group_id: String,
    pub group_name: String,
    pub group_lead_agent_id: String,
    pub group_lead_agent_name: String,
    pub assignee_agent_id: Option<String>,
    pub assignee_name: Option<String>,
    pub state: String,
    pub budget_spent_tokens: i64,
    pub budget_remaining_tokens: i64,
    pub deadline_ms: Option<i64>,
    pub verification: String,
    pub result_summary: Option<String>,
    pub result_claim_count: i64,
    pub result_artifact_count: i64,
    pub result_evidence_count: i64,
    pub artifact_library_asset_id: Option<String>,
    pub artifact_attachment_id: Option<String>,
    pub artifact_coding_artifact_id: Option<String>,
    pub open_question_count: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_projection: Option<serde_json::Value>,
    pub updated_at_ms: i64,
}

/// One bounded page of the owner's work queue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct OwnerWorkItemsResponse {
    pub items: Vec<OwnerWorkItem>,
    pub next_cursor: Option<String>,
}

/// The request body that turns one completed run into a playbook
/// draft. The viewer is the owner root agent that may see the subtree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CapturePlaybookDraftRequest {
    pub viewer_agent_id: String,
}

/// One named class of content the capture could not carry. The
/// draft says what it left out instead of pretending it captured everything.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CaptureOmission {
    pub code: String,
    pub count: i64,
}

/// The deterministic admission outcome for the captured draft.
/// `evaluated` is false when the capture could not run the admission check.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CaptureAdmissionPreview {
    pub evaluated: bool,
    pub admitted: bool,
    pub reason: String,
}

/// What the capture saw before the owner reads the draft.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CapturePreview {
    pub steps_captured: i64,
    pub omitted_argument_bytes: i64,
    pub detected_redactions: i64,
    pub result_metadata_available: bool,
}

/// The captured draft and its admission outcome. The capture never
/// promotes the draft; admission stays the only path that can.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CapturePlaybookDraftResponse {
    pub run_id: String,
    pub agent_id: String,
    pub draft_id: String,
    pub playbook: AgentPlaybook,
    pub reused: bool,
    pub preview: CapturePreview,
    pub admission: CaptureAdmissionPreview,
    pub omissions: Vec<CaptureOmission>,
}

/// One account as the administrator sees it. It carries control-plane
/// fields only: no content row, no password hash and no data root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AdminAccount {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub role: String,
    pub state: String,
    pub must_change_password: bool,
    pub created_at_ms: i64,
    pub last_login_at_ms: Option<i64>,
    pub disabled_at_ms: Option<i64>,
    /// Whether this account's runtime is open right now.
    pub open_runtime: bool,
}

/// The accounts the administrator may see.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AdminAccountList {
    pub accounts: Vec<AdminAccount>,
    /// The bound on open account runtimes.
    pub open_runtime_limit: usize,
    /// How many account runtimes are open right now.
    pub open_runtime_count: usize,
    /// Continue the account keyset when another page exists.
    pub next_cursor: Option<String>,
}

/// One account in a response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AdminAccountResponse {
    pub account: AdminAccount,
}

/// The account creation payload. The password is hashed by the control
/// plane and never stored in the clear.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CreateAccountRequest {
    pub username: String,
    pub password: String,
    pub display_name: Option<String>,
    pub role: Option<String>,
}

/// The account update payload. Every field is optional; a new password
/// forces a change at the next login.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UpdateAccountRequest {
    pub role: Option<String>,
    pub state: Option<String>,
    pub password: Option<String>,
}

/// A control-plane role and its effective membership.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AdminRole {
    pub id: String,
    pub name: String,
    pub builtin: bool,
    pub permissions: Vec<String>,
    pub member_count: i64,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AdminRoleList {
    pub roles: Vec<AdminRole>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AdminRoleResponse {
    pub role: AdminRole,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CreateRoleRequest {
    pub name: String,
    pub permissions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UpdateRoleRequest {
    pub name: String,
    pub permissions: Vec<String>,
    pub updated_at_ms: i64,
}

/// Safe session metadata; no token or token hash is exposed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AdminSession {
    pub id: String,
    pub account_id: String,
    pub username: String,
    pub current: bool,
    pub created_at_ms: i64,
    pub last_seen_at_ms: i64,
    pub expires_at_ms: i64,
    pub user_agent: Option<String>,
    pub source_addr: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AdminSessionList {
    pub sessions: Vec<AdminSession>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AdminAuditRow {
    pub id: String,
    pub actor_account_id: Option<String>,
    pub action: String,
    pub target: Option<String>,
    pub result: String,
    pub detail_json: Option<String>,
    pub source_addr: Option<String>,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AdminAuditList {
    pub rows: Vec<AdminAuditRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AdminServerSettings {
    pub public_url: Option<String>,
    pub registration_policy: String,
    pub control_schema_version: i64,
    pub account_requests_per_minute: u32,
    pub account_burst: u32,
    pub address_requests_per_minute: u32,
    pub address_burst: u32,
    pub max_sse_streams_per_account: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UpdateAdminServerSettingsRequest {
    pub public_url: Option<String>,
    pub registration_policy: Option<String>,
    pub account_requests_per_minute: Option<u32>,
    pub account_burst: Option<u32>,
    pub address_requests_per_minute: Option<u32>,
    pub address_burst: Option<u32>,
    pub max_sse_streams_per_account: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AdminRevokeResponse {
    pub revoked: bool,
    pub revoked_count: usize,
}
