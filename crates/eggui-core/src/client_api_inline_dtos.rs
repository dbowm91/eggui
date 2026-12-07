//! Named shared DTOs for anonymous request/response shapes in the web client.
//!
//! These types make the full existing JSON surface available to the generated
//! client even where api.ts historically used an inline object literal.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiCheckConnectionResponse {
    pub connected: bool,
    pub model_count: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiImportBundleResponse {
    pub preview: super::client_api_dtos::ImportPreviewCounts,
    pub imported: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiRevokeAgentGrantResponse {
    pub revoked: bool,
    pub revoked_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiResolveCapabilityRequestResponse {
    pub resolved: bool,
    pub decision: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiPromoteMemoryQuarantineResponse {
    pub promoted: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiRejectMemoryQuarantineResponse {
    pub rejected: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiEditMemoryQuarantineResponse {
    pub id: String,
    pub title: String,
    pub content: String,
    pub updated_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiAgentTeamListResponse {
    pub teams: Vec<super::client_api_dtos::AgentTeam>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiAgentActivityResponse {
    pub agent_id: String,
    pub entries: Vec<super::client_api_dtos::AgentActivityEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiBotCapabilityDeniedResponse {
    pub denied: Vec<super::client_api_dtos::BotCapabilitySummaryDeniedItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiBotAutonomy {
    pub autonomous: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiApplyMemoryProposalResponse {
    pub status: String,
    pub memory_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiStatusResponse {
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiAttachmentExtractionResponse {
    pub extraction: super::client_api_dtos::AttachmentExtraction,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiLibrarySaveResponse {
    pub asset: super::client_api_dtos::LibraryAsset,
    pub created: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiBotMcpCapabilitiesPaused {
    pub capabilities_paused: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiEnabled {
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiMcpConsent {
    pub allowed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiBrowserProfileResetResponse {
    pub reset: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiCodingWorkspaceDeletedResponse {
    pub deleted: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiCodingArtifactRemovedResponse {
    pub removed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiWebSearchResponse {
    pub results: Vec<super::client_api_dtos::WebEvidence>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiLatestMessageResponse {
    #[serde(default)]
    #[schemars(required)]
    pub message: Option<super::client_api_dtos::LatestMessage>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiConversationMessagesResponse {
    pub messages: Vec<super::client_api_dtos::ConversationMessage>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiConversationQuestionsResponse {
    pub questions: Vec<super::client_api_dtos::QuestionSet>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiUnreadNotificationCountResponse {
    pub unread: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiAgentMessagesEnvelope {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub messages: Option<Vec<super::client_api_dtos::AgentMessageRecord>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiAgentGrantsEnvelope {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grants: Option<Vec<super::client_api_dtos::AgentGrantRecord>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiAgentAuditEnvelope {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entries: Option<Vec<super::client_api_dtos::AgentAuditEntry>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiMemoryQuarantineEnvelope {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<super::client_api_dtos::MemoryQuarantineItem>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiWorkspaceInvalidationPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiUploadErrorPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiCreateFolderRequest {
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiUpdateOrganizationRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiAssignFolderRequest {
    pub folder_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiSaveDraftRequest {
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum ApiImportBundleMode {
    #[serde(rename = "merge")]
    Merge,
    #[serde(rename = "replace")]
    Replace,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiImportBundleRequest {
    pub bundle: super::client_api_dtos::PortableBundle,
    pub mode: ApiImportBundleMode,
    pub dry_run: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiCreateConversationRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_consent: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiPluginToolCallRequest {
    pub tool: String,
    pub arguments: std::collections::BTreeMap<String, serde_json::Value>,
    pub source: ApiPluginToolCallSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum ApiPluginToolCallSource {
    #[serde(rename = "widget")]
    Widget,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiPluginUiSessionRequest {
    pub resource_uri: String,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum ApiRunTool {
    #[serde(rename = "deepresearch")]
    DeepResearch,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiEditMessageRequest {
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<ApiRunTool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiGenerateMessageRequest {
    pub model_connection_id: String,
    pub model_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_level: Option<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiQuestionAnswersRequest {
    pub answers: Vec<super::client_api_dtos::QuestionAnswer>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiAgentQuestionAnswerRequest {
    pub answer: String,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum ApiCapabilityDecision {
    #[serde(rename = "grant")]
    Grant,
    #[serde(rename = "deny")]
    Deny,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiCapabilityRequestDecisionRequest {
    pub decision: ApiCapabilityDecision,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiPromoteMemoryQuarantineRequest {
    pub expected_updated_at_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiRejectMemoryQuarantineRequest {
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiWaiveTaskItemRequest {
    pub notes: String,
}

/// A014: the owner verifies a work item from the queue. The actor is the owner
/// root agent; the store keeps the rule that the assignee never verifies its
/// own item and that only the parent tree may verify a child's result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiVerifyTaskItemRequest {
    pub root_agent_id: String,
    pub decision: String,
    pub notes: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiBotCapabilityRequest {
    pub capability: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiTemporaryBotBudgetRequest {
    pub extra: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiApplyMemoryProposalRequest {
    pub confirm_protected: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiRejectMemoryProposalRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiLibraryAssetSaveRequest {
    pub attachment_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiGrantBotMcpToolRequest {
    pub server_id: String,
    pub tool_name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiApproveMcpToolRequest {
    pub metadata_hash: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiCodingRuntimeRollbackRequest {
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiDeleteCodingWorkspaceFilesRequest {
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiWebSearchRequest {
    pub query: String,
    pub max_results: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiCreateAgentGrantOptions {
    pub agent_id: String,
    pub capability: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<std::collections::BTreeMap<String, serde_json::Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at_ms: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiCreateAgentGrantRequest {
    pub capability: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<std::collections::BTreeMap<String, serde_json::Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at_ms: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiEditMemoryQuarantineRequest {
    pub title: String,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiPatchLibraryAssetRequest {
    pub favorite: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiCreateCodingWorkspaceRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiStartRunRequest {
    pub user_content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<ApiRunTool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment_ids: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_ids: Option<Vec<String>>,
    pub model_connection_id: String,
    pub model_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_level: Option<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiEmptyRequest {}

/// Schema root for every anonymous wire shape present in api.ts.
#[derive(JsonSchema)]
#[schemars(title = "EggUI Client API inline DTO inventory")]
pub struct ClientApiInlineTypeCatalog {
    pub check_connection_response: ApiCheckConnectionResponse,
    pub import_bundle_response: ApiImportBundleResponse,
    pub revoke_agent_grant_response: ApiRevokeAgentGrantResponse,
    pub resolve_capability_request_response: ApiResolveCapabilityRequestResponse,
    pub promote_memory_quarantine_response: ApiPromoteMemoryQuarantineResponse,
    pub reject_memory_quarantine_response: ApiRejectMemoryQuarantineResponse,
    pub edit_memory_quarantine_response: ApiEditMemoryQuarantineResponse,
    pub agent_team_list_response: ApiAgentTeamListResponse,
    pub agent_activity_response: ApiAgentActivityResponse,
    pub bot_capability_denied_response: ApiBotCapabilityDeniedResponse,
    pub bot_autonomy: ApiBotAutonomy,
    pub apply_memory_proposal_response: ApiApplyMemoryProposalResponse,
    pub status_response: ApiStatusResponse,
    pub attachment_extraction_response: ApiAttachmentExtractionResponse,
    pub library_save_response: ApiLibrarySaveResponse,
    pub bot_mcp_capabilities_paused: ApiBotMcpCapabilitiesPaused,
    pub enabled: ApiEnabled,
    pub mcp_consent: ApiMcpConsent,
    pub browser_profile_reset_response: ApiBrowserProfileResetResponse,
    pub coding_workspace_deleted_response: ApiCodingWorkspaceDeletedResponse,
    pub coding_artifact_removed_response: ApiCodingArtifactRemovedResponse,
    pub web_search_response: ApiWebSearchResponse,
    pub latest_message_response: ApiLatestMessageResponse,
    pub conversation_messages_response: ApiConversationMessagesResponse,
    pub conversation_questions_response: ApiConversationQuestionsResponse,
    pub unread_notification_count_response: ApiUnreadNotificationCountResponse,
    pub agent_messages_envelope: ApiAgentMessagesEnvelope,
    pub agent_grants_envelope: ApiAgentGrantsEnvelope,
    pub agent_audit_envelope: ApiAgentAuditEnvelope,
    pub memory_quarantine_envelope: ApiMemoryQuarantineEnvelope,
    pub workspace_invalidation_payload: ApiWorkspaceInvalidationPayload,
    pub upload_error_payload: ApiUploadErrorPayload,
    pub create_folder_request: ApiCreateFolderRequest,
    pub update_organization_request: ApiUpdateOrganizationRequest,
    pub assign_folder_request: ApiAssignFolderRequest,
    pub save_draft_request: ApiSaveDraftRequest,
    pub import_bundle_mode: ApiImportBundleMode,
    pub import_bundle_request: ApiImportBundleRequest,
    pub create_conversation_request: ApiCreateConversationRequest,
    pub plugin_tool_call_request: ApiPluginToolCallRequest,
    pub plugin_tool_call_source: ApiPluginToolCallSource,
    pub plugin_ui_session_request: ApiPluginUiSessionRequest,
    pub run_tool: ApiRunTool,
    pub edit_message_request: ApiEditMessageRequest,
    pub generate_message_request: ApiGenerateMessageRequest,
    pub question_answers_request: ApiQuestionAnswersRequest,
    pub agent_question_answer_request: ApiAgentQuestionAnswerRequest,
    pub capability_decision: ApiCapabilityDecision,
    pub capability_request_decision_request: ApiCapabilityRequestDecisionRequest,
    pub promote_memory_quarantine_request: ApiPromoteMemoryQuarantineRequest,
    pub reject_memory_quarantine_request: ApiRejectMemoryQuarantineRequest,
    pub waive_task_item_request: ApiWaiveTaskItemRequest,
    pub verify_task_item_request: ApiVerifyTaskItemRequest,
    pub bot_capability_request: ApiBotCapabilityRequest,
    pub temporary_bot_budget_request: ApiTemporaryBotBudgetRequest,
    pub apply_memory_proposal_request: ApiApplyMemoryProposalRequest,
    pub reject_memory_proposal_request: ApiRejectMemoryProposalRequest,
    pub library_asset_save_request: ApiLibraryAssetSaveRequest,
    pub grant_bot_mcp_tool_request: ApiGrantBotMcpToolRequest,
    pub approve_mcp_tool_request: ApiApproveMcpToolRequest,
    pub coding_runtime_rollback_request: ApiCodingRuntimeRollbackRequest,
    pub delete_coding_workspace_files_request: ApiDeleteCodingWorkspaceFilesRequest,
    pub web_search_request: ApiWebSearchRequest,
    pub create_agent_grant_options: ApiCreateAgentGrantOptions,
    pub create_agent_grant_request: ApiCreateAgentGrantRequest,
    pub edit_memory_quarantine_request: ApiEditMemoryQuarantineRequest,
    pub patch_library_asset_request: ApiPatchLibraryAssetRequest,
    pub create_coding_workspace_request: ApiCreateCodingWorkspaceRequest,
    pub start_run_request: ApiStartRunRequest,
    pub empty_request: ApiEmptyRequest,
}
