//! Build-time schema for the shared local client contract.

use schemars::{JsonSchema, generate::SchemaSettings};

/// A type catalog keeps the schema generator rooted in the wire DTOs rather
/// than defining parallel JSON shapes or publishing persistence internals.
#[derive(JsonSchema)]
#[schemars(title = "EggUI Client API shared wire types")]
pub struct ClientApiTypeCatalog {
    pub api_error: crate::ApiError,
    pub inline_api_dtos: crate::client_api_inline_dtos::ClientApiInlineTypeCatalog,
    pub health: crate::client_api_dtos::Health,
    pub connection: crate::client_api_dtos::Connection,
    pub connection_input: crate::client_api_dtos::ConnectionInput,
    pub image_capability: crate::client_api_dtos::ImageCapability,
    pub thinking_capability: crate::client_api_dtos::ThinkingCapability,
    pub model: crate::client_api_dtos::Model,
    pub conversation: crate::client_api_dtos::Conversation,
    pub message: crate::client_api_dtos::Message,
    pub branch: crate::client_api_dtos::Branch,
    pub conversation_detail: crate::ConversationDetail,
    pub search_result: crate::client_api_dtos::SearchResult,
    pub memory_mode: crate::client_api_dtos::MemoryMode,
    pub folder: crate::client_api_dtos::Folder,
    pub folder_patch: crate::client_api_dtos::FolderPatch,
    pub draft: crate::client_api_dtos::Draft,
    pub widget_snapshot_row: crate::client_api_dtos::WidgetSnapshotRow,
    pub widget_snapshot: crate::client_api_dtos::WidgetSnapshot,
    pub widget_snapshot_input: crate::client_api_dtos::WidgetSnapshotInput,
    pub attachment_kind: crate::client_api_dtos::AttachmentKind,
    pub attachment_extraction_state: crate::client_api_dtos::AttachmentExtractionState,
    pub attachment_extraction: crate::client_api_dtos::AttachmentExtraction,
    pub attachment_source: crate::client_api_dtos::AttachmentSource,
    pub attachment: crate::client_api_dtos::Attachment,
    pub attachment_meta: crate::client_api_dtos::AttachmentMeta,
    pub attachment_storage: crate::client_api_dtos::AttachmentStorage,
    pub attachment_capability_value: crate::client_api_dtos::AttachmentCapabilityValue,
    pub plugin_summary: crate::client_api_dtos::PluginSummary,
    pub plugin_csp: crate::client_api_dtos::PluginCsp,
    pub plugin_tool_ui: crate::client_api_dtos::PluginToolUi,
    pub plugin_tool_annotations: crate::client_api_dtos::PluginToolAnnotations,
    pub plugin_tool: crate::client_api_dtos::PluginTool,
    pub plugin_tools: crate::client_api_dtos::PluginTools,
    pub plugin_ui_session: crate::client_api_dtos::PluginUiSession,
    pub plugin_call_content: crate::client_api_dtos::PluginCallContent,
    pub plugin_call_result: crate::client_api_dtos::PluginCallResult,
    pub plugin_add_input: crate::client_api_dtos::PluginAddInput,
    pub plugin_patch_input: crate::client_api_dtos::PluginPatchInput,
    pub widget_part: crate::client_api_dtos::WidgetPart,
    pub web_evidence: crate::client_api_dtos::WebEvidence,
    pub eggsearch_provider_status: crate::client_api_dtos::EggsearchProviderStatus,
    pub eggsearch_status: crate::client_api_dtos::EggsearchStatus,
    pub web_search_tier: crate::client_api_dtos::WebSearchTier,
    pub coding_runtime_state: crate::client_api_dtos::CodingRuntimeState,
    pub coding_runtime_issue: crate::client_api_dtos::CodingRuntimeIssue,
    pub coding_runtime_status: crate::client_api_dtos::CodingRuntimeStatus,
    pub coding_workspace_state: crate::client_api_dtos::CodingWorkspaceState,
    pub coding_workspace: crate::client_api_dtos::CodingWorkspace,
    pub coding_workspace_list: crate::client_api_dtos::CodingWorkspaceList,
    pub coding_workspace_file_kind: crate::client_api_dtos::CodingWorkspaceFileKind,
    pub coding_workspace_file_entry: crate::client_api_dtos::CodingWorkspaceFileEntry,
    pub coding_workspace_files: crate::client_api_dtos::CodingWorkspaceFiles,
    pub coding_workspace_files_delete_failure:
        crate::client_api_dtos::CodingWorkspaceFilesDeleteFailure,
    pub coding_workspace_files_delete_result:
        crate::client_api_dtos::CodingWorkspaceFilesDeleteResult,
    pub coding_workspace_storage: crate::client_api_dtos::CodingWorkspaceStorage,
    pub coding_workspace_probe_result: crate::client_api_dtos::CodingWorkspaceProbeResult,
    pub coding_workspace_probe: crate::client_api_dtos::CodingWorkspaceProbe,
    pub coding_workspace_settings: crate::client_api_dtos::CodingWorkspaceSettings,
    pub coding_network_mode: crate::client_api_dtos::CodingNetworkMode,
    pub coding_delegation_settings: crate::client_api_dtos::CodingDelegationSettings,
    pub coding_image_status: crate::client_api_dtos::CodingImageStatus,
    pub coding_result_part: crate::client_api_dtos::CodingResultPart,
    pub coding_artifact_kind: crate::client_api_dtos::CodingArtifactKind,
    pub coding_artifact_part: crate::client_api_dtos::CodingArtifactPart,
    pub document_format: crate::client_api_dtos::DocumentFormat,
    pub document_part: crate::client_api_dtos::DocumentPart,
    pub coding_preview_grant: crate::client_api_dtos::CodingPreviewGrant,
    pub tool_category_name: crate::client_api_dtos::ToolCategoryName,
    pub tool_capability_name: crate::client_api_dtos::ToolCapabilityName,
    pub tool_surface_name: crate::client_api_dtos::ToolSurfaceName,
    pub tool_row: crate::client_api_dtos::ToolRow,
    pub mcp_tool_state: crate::client_api_dtos::McpToolState,
    pub mcp_server_tool: crate::client_api_dtos::McpServerTool,
    pub mcp_server_summary: crate::client_api_dtos::McpServerSummary,
    pub mcp_payload: crate::client_api_dtos::McpPayload,
    pub mcp_review_tool: crate::client_api_dtos::McpReviewTool,
    pub mcp_review: crate::client_api_dtos::McpReview,
    pub mcp_server_input: crate::client_api_dtos::McpServerInput,
    pub mcp_server_patch: crate::client_api_dtos::McpServerPatch,
    pub tool_surface_budget: crate::client_api_dtos::ToolSurfaceBudget,
    pub tool_list: crate::client_api_dtos::ToolList,
    pub app_settings: crate::client_api_dtos::AppSettings,
    pub scheduled_task_kind: crate::client_api_dtos::ScheduledTaskKind,
    pub scheduled_task_state: crate::client_api_dtos::ScheduledTaskState,
    pub scheduled_task_trigger: crate::client_api_dtos::ScheduledTaskTrigger,
    pub scheduled_task_run_status: crate::client_api_dtos::ScheduledTaskRunStatus,
    pub scheduled_task_notification_mode: crate::client_api_dtos::ScheduledTaskNotificationMode,
    pub scheduled_task: crate::client_api_dtos::ScheduledTask,
    pub scheduled_task_run: crate::client_api_dtos::ScheduledTaskRun,
    pub scheduled_task_input: crate::client_api_dtos::ScheduledTaskInput,
    pub scheduled_task_patch: crate::client_api_dtos::ScheduledTaskPatch,
    pub notification_record: crate::client_api_dtos::NotificationRecord,
    pub bot_state: crate::client_api_dtos::BotState,
    pub bot_onboarding: crate::client_api_dtos::BotOnboarding,
    pub bot_wake_trigger: crate::client_api_dtos::BotWakeTrigger,
    pub bot_wake_state: crate::client_api_dtos::BotWakeState,
    pub bot_wake_record: crate::client_api_dtos::BotWakeRecord,
    pub bot_check_condition: crate::client_api_dtos::BotCheckCondition,
    pub bot_check_state: crate::client_api_dtos::BotCheckState,
    pub bot_check_outcome: crate::client_api_dtos::BotCheckOutcome,
    pub bot_check_run: crate::client_api_dtos::BotCheckRun,
    pub bot_check: crate::client_api_dtos::BotCheck,
    pub bot_check_patch: crate::client_api_dtos::BotCheckPatch,
    pub agent_kind: crate::client_api_dtos::AgentKind,
    pub agent_lifetime: crate::client_api_dtos::AgentLifetime,
    pub agent_state: crate::client_api_dtos::AgentState,
    pub agent_record: crate::client_api_dtos::AgentRecord,
    pub agent_grant_record: crate::client_api_dtos::AgentGrantRecord,
    pub agent_audit_entry: crate::client_api_dtos::AgentAuditEntry,
    pub memory_quarantine_item: crate::client_api_dtos::MemoryQuarantineItem,
    pub agent_memory_episode: crate::client_api_dtos::AgentMemoryEpisode,
    pub agent_memory_summary_node: crate::client_api_dtos::AgentMemorySummaryNode,
    pub agent_memory_bundle: crate::client_api_dtos::AgentMemoryBundle,
    pub playbook_evidence_ref: crate::client_api_dtos::PlaybookEvidenceRef,
    pub agent_playbook: crate::client_api_dtos::AgentPlaybook,
    pub new_agent_playbook: crate::client_api_dtos::NewAgentPlaybook,
    pub playbook_admission: crate::client_api_dtos::PlaybookAdmission,
    pub playbook_run: crate::client_api_dtos::PlaybookRun,
    pub playbook_promotion_proposal: crate::client_api_dtos::PlaybookPromotionProposal,
    pub bot_memory_policy: crate::client_api_dtos::BotMemoryPolicy,
    pub bot_memory_maintenance: crate::client_api_dtos::BotMemoryMaintenance,
    pub bot_memory_episode: crate::client_api_dtos::BotMemoryEpisode,
    pub bot_memory_episodes_response: crate::client_api_dtos::BotMemoryEpisodesResponse,
    pub memory_harness_config: crate::client_api_dtos::MemoryHarnessConfig,
    pub memory_harness_profile_status: crate::client_api_dtos::MemoryHarnessProfileStatus,
    pub memory_harness_profile_created_by: crate::client_api_dtos::MemoryHarnessProfileCreatedBy,
    pub memory_harness_run_kind: crate::client_api_dtos::MemoryHarnessRunKind,
    pub memory_harness_run_status: crate::client_api_dtos::MemoryHarnessRunStatus,
    pub memory_harness_edit_decision: crate::client_api_dtos::MemoryHarnessEditDecision,
    pub memory_harness_edit_canary_result: crate::client_api_dtos::MemoryHarnessEditCanaryResult,
    pub bot_memory_profile_source: crate::client_api_dtos::BotMemoryProfileSource,
    pub memory_harness_profile: crate::client_api_dtos::MemoryHarnessProfile,
    pub memory_harness_run: crate::client_api_dtos::MemoryHarnessRun,
    pub memory_harness_edit: crate::client_api_dtos::MemoryHarnessEdit,
    pub bot_memory_harness_state: crate::client_api_dtos::BotMemoryHarnessState,
    pub memory_harness_log: crate::client_api_dtos::MemoryHarnessLog,
    pub resolved_bot_memory_profile: crate::client_api_dtos::ResolvedBotMemoryProfile,
    pub new_memory_harness_profile: crate::client_api_dtos::NewMemoryHarnessProfile,
    pub new_memory_harness_run: crate::client_api_dtos::NewMemoryHarnessRun,
    pub patch_bot_memory_harness: crate::client_api_dtos::PatchBotMemoryHarness,
    pub assign_bot_memory_profile: crate::client_api_dtos::AssignBotMemoryProfile,
    pub retire_memory_harness_profile_result:
        crate::client_api_dtos::RetireMemoryHarnessProfileResult,
    pub active_agent_group: crate::client_api_dtos::ActiveAgentGroup,
    pub agent_tree_node: crate::client_api_dtos::AgentTreeNode,
    pub agent_detail: crate::client_api_dtos::AgentDetail,
    pub agent_team_lead: crate::client_api_dtos::AgentTeamLead,
    pub agent_team_agent: crate::client_api_dtos::AgentTeamAgent,
    pub agent_team_group: crate::client_api_dtos::AgentTeamGroup,
    pub agent_team: crate::client_api_dtos::AgentTeam,
    pub agent_activity_entry: crate::client_api_dtos::AgentActivityEntry,
    pub bot_capability_summary: crate::client_api_dtos::BotCapabilitySummary,
    pub new_agent: crate::client_api_dtos::NewAgent,
    pub agent_patch: crate::client_api_dtos::AgentPatch,
    pub task_group_state: crate::client_api_dtos::TaskGroupState,
    pub task_item_state: crate::client_api_dtos::TaskItemState,
    pub task_group_record: crate::client_api_dtos::TaskGroupRecord,
    pub new_task_group: crate::client_api_dtos::NewTaskGroup,
    pub task_group_patch: crate::client_api_dtos::TaskGroupPatch,
    pub task_item_record: crate::client_api_dtos::TaskItemRecord,
    pub new_task_item: crate::client_api_dtos::NewTaskItem,
    pub task_item_patch: crate::client_api_dtos::TaskItemPatch,
    pub agent_task_event: crate::client_api_dtos::AgentTaskEvent,
    pub task_group_rollup: crate::client_api_dtos::TaskGroupRollup,
    pub task_group_detail: crate::client_api_dtos::TaskGroupDetail,
    pub agent_usage_rollup: crate::client_api_dtos::AgentUsageRollup,
    pub agent_note_record: crate::client_api_dtos::AgentNoteRecord,
    pub blackboard_entry_record: crate::client_api_dtos::BlackboardEntryRecord,
    pub owner_queue_item: crate::client_api_dtos::OwnerQueueItem,
    pub owner_lifecycle_action: crate::client_api_dtos::OwnerLifecycleAction,
    pub owner_lifecycle_request: crate::client_api_dtos::OwnerLifecycleRequest,
    pub agent_message_record: crate::client_api_dtos::AgentMessageRecord,
    pub cut_request: crate::client_api_dtos::CutRequest,
    pub cut_plan_request: crate::client_api_dtos::CutPlanRequest,
    pub cut_decision_request: crate::client_api_dtos::CutDecisionRequest,
    pub agent_lifecycle_result: crate::client_api_dtos::AgentLifecycleResult,
    pub create_agent_note: crate::client_api_dtos::CreateAgentNote,
    pub update_agent_note: crate::client_api_dtos::UpdateAgentNote,
    pub create_blackboard_entry: crate::client_api_dtos::CreateBlackboardEntry,
    pub update_blackboard_entry: crate::client_api_dtos::UpdateBlackboardEntry,
    pub bot_record: crate::client_api_dtos::BotRecord,
    pub bot_continuity: crate::client_api_dtos::BotContinuity,
    pub bot_context_section_name: crate::client_api_dtos::BotContextSectionName,
    pub bot_context_section: crate::client_api_dtos::BotContextSection,
    pub bot_context_preview: crate::client_api_dtos::BotContextPreview,
    pub conversation_context: crate::client_api_dtos::ConversationContext,
    pub conversation_context_measure: crate::client_api_dtos::ConversationContextMeasure,
    pub conversation_context_source: crate::client_api_dtos::ConversationContextSource,
    pub conversation_dream_state: crate::client_api_dtos::ConversationDreamState,
    pub archived_transcript: crate::client_api_dtos::ArchivedTranscript,
    pub archived_message: crate::client_api_dtos::ArchivedMessage,
    pub bot_patch: crate::client_api_dtos::BotPatch,
    pub bot_mcp_available_tool: crate::client_api_dtos::BotMcpAvailableTool,
    pub bot_mcp_tool_grant: crate::client_api_dtos::BotMcpToolGrant,
    pub bot_mcp_approval: crate::client_api_dtos::BotMcpApproval,
    pub bot_mcp_audit: crate::client_api_dtos::BotMcpAudit,
    pub bot_mcp_capabilities: crate::client_api_dtos::BotMcpCapabilities,
    pub bot_mcp_execution: crate::client_api_dtos::BotMcpExecution,
    pub bot_usage_day: crate::client_api_dtos::BotUsageDay,
    pub research_audit: crate::client_api_dtos::ResearchAudit,
    pub research_paper_export: crate::client_api_dtos::ResearchPaperExport,
    pub research_paper: crate::client_api_dtos::ResearchPaper,
    pub bundle_claim: crate::client_api_dtos::BundleClaim,
    pub bundle_source: crate::client_api_dtos::BundleSource,
    pub bundle_coverage: crate::client_api_dtos::BundleCoverage,
    pub research_bundle_part: crate::client_api_dtos::ResearchBundlePart,
    pub work_event: crate::client_api_dtos::WorkEvent,
    pub work_trace: crate::client_api_dtos::WorkTrace,
    pub memory_scope: crate::client_api_dtos::MemoryScope,
    pub memory_kind: crate::client_api_dtos::MemoryKind,
    pub memory_sensitivity: crate::client_api_dtos::MemorySensitivity,
    pub memory_origin: crate::client_api_dtos::MemoryOrigin,
    pub memory_status: crate::client_api_dtos::MemoryStatus,
    pub memory_list_status: crate::client_api_dtos::MemoryListStatus,
    pub memory_superseded_reason: crate::client_api_dtos::MemorySupersededReason,
    pub memory_evidence_role: crate::client_api_dtos::MemoryEvidenceRole,
    pub memory_job_state: crate::client_api_dtos::MemoryJobState,
    pub memory_job_counts: crate::client_api_dtos::MemoryJobCounts,
    pub memory_maintenance_counts: crate::client_api_dtos::MemoryMaintenanceCounts,
    pub memory_health_status_counts: crate::client_api_dtos::MemoryHealthStatusCounts,
    pub memory_health_artifact_counts: crate::client_api_dtos::MemoryHealthArtifactCounts,
    pub memory_health_protected_counts: crate::client_api_dtos::MemoryHealthProtectedCounts,
    pub memory_health_maintenance_run: crate::client_api_dtos::MemoryHealthMaintenanceRun,
    pub memory_health: crate::client_api_dtos::MemoryHealth,
    pub memory_status_overview: crate::client_api_dtos::MemoryStatusOverview,
    pub memory_item: crate::client_api_dtos::MemoryItem,
    pub memory_list_entry: crate::client_api_dtos::MemoryListEntry,
    pub memory_summary_record: crate::client_api_dtos::MemorySummaryRecord,
    pub memory_summaries_overview: crate::client_api_dtos::MemorySummariesOverview,
    pub memory_consolidate_result: crate::client_api_dtos::MemoryConsolidateResult,
    pub memory_source_kind: crate::client_api_dtos::MemorySourceKind,
    pub memory_source_scope: crate::client_api_dtos::MemorySourceScope,
    pub memory_source_ref: crate::client_api_dtos::MemorySourceRef,
    pub memory_input: crate::client_api_dtos::MemoryInput,
    pub memory_patch: crate::client_api_dtos::MemoryPatch,
    pub memory_list_query: crate::client_api_dtos::MemoryListQuery,
    pub memory_clear_result: crate::client_api_dtos::MemoryClearResult,
    pub memory_rebuild_result: crate::client_api_dtos::MemoryRebuildResult,
    pub portable_bundle: crate::client_api_dtos::PortableBundle,
    pub run: crate::client_api_dtos::Run,
    pub generation_event: crate::GenerationEvent,
    pub import_preview_counts: crate::client_api_dtos::ImportPreviewCounts,
    pub patch_conversation: crate::client_api_dtos::PatchConversation,
    pub question_option: crate::client_api_dtos::QuestionOption,
    pub pending_question: crate::client_api_dtos::PendingQuestion,
    pub question_answer: crate::client_api_dtos::QuestionAnswer,
    pub question_set: crate::client_api_dtos::QuestionSet,
    pub latest_message: crate::client_api_dtos::LatestMessage,
    pub conversation_message: crate::client_api_dtos::ConversationMessage,
    pub memory_proposal: crate::client_api_dtos::MemoryProposal,
    pub memory_proposal_list: crate::client_api_dtos::MemoryProposalList,
    pub library_kind: crate::client_api_dtos::LibraryKind,
    pub library_origin: crate::client_api_dtos::LibraryOrigin,
    pub library_asset: crate::client_api_dtos::LibraryAsset,
    pub library_storage: crate::client_api_dtos::LibraryStorage,
    pub library_query: crate::client_api_dtos::LibraryQuery,
    pub library_purge_result: crate::client_api_dtos::LibraryPurgeResult,
    pub library_trash_result: crate::client_api_dtos::LibraryTrashResult,
    pub page: crate::client_api_dtos::Page,
    pub page_summary: crate::client_api_dtos::PageSummary,
    pub page_revision: crate::client_api_dtos::PageRevision,
    pub page_asset: crate::client_api_dtos::PageAsset,
    pub page_detail: crate::client_api_dtos::PageDetail,
    pub page_chat_summary: crate::client_api_dtos::PageChatSummary,
    pub page_source: crate::client_api_dtos::PageSource,
    pub page_proposal: crate::client_api_dtos::PageProposal,
    pub add_page_source_input: crate::client_api_dtos::AddPageSourceInput,
    pub apply_page_proposal_input: crate::client_api_dtos::ApplyPageProposalInput,
    pub page_proposal_apply_result: crate::client_api_dtos::PageProposalApplyResult,
    pub page_proposal_reject_result: crate::client_api_dtos::PageProposalRejectResult,
    pub page_refresh_result: crate::client_api_dtos::PageRefreshResult,
    pub page_schedule_result: crate::client_api_dtos::PageScheduleResult,
    pub page_refresh_input: crate::client_api_dtos::PageRefreshInput,
    pub page_schedule_input: crate::client_api_dtos::PageScheduleInput,
    pub page_list_query: crate::client_api_dtos::PageListQuery,
    pub create_page_input: crate::client_api_dtos::CreatePageInput,
    pub update_page_input: crate::client_api_dtos::UpdatePageInput,
    pub restore_page_revision_input: crate::client_api_dtos::RestorePageRevisionInput,
    pub attach_page_asset_input: crate::client_api_dtos::AttachPageAssetInput,
    pub auth_account: crate::client_api_dtos::AuthAccount,
    pub auth_session: crate::client_api_dtos::AuthSession,
    pub login_request: crate::client_api_dtos::LoginRequest,
    pub password_change_request: crate::client_api_dtos::PasswordChangeRequest,
    pub logout_response: crate::client_api_dtos::LogoutResponse,
    pub capability_policy_entry: crate::client_api_dtos::CapabilityPolicyEntry,
    pub capability_policy: crate::client_api_dtos::CapabilityPolicy,
    pub set_capability_policy_request: crate::client_api_dtos::SetCapabilityPolicyRequest,
    pub owner_work_item: crate::client_api_dtos::OwnerWorkItem,
    pub owner_work_items_response: crate::client_api_dtos::OwnerWorkItemsResponse,
    pub capture_playbook_draft_request: crate::client_api_dtos::CapturePlaybookDraftRequest,
    pub capture_omission: crate::client_api_dtos::CaptureOmission,
    pub capture_admission_preview: crate::client_api_dtos::CaptureAdmissionPreview,
    pub capture_preview: crate::client_api_dtos::CapturePreview,
    pub capture_playbook_draft_response: crate::client_api_dtos::CapturePlaybookDraftResponse,
    pub admin_account: crate::client_api_dtos::AdminAccount,
    pub admin_account_list: crate::client_api_dtos::AdminAccountList,
    pub admin_account_response: crate::client_api_dtos::AdminAccountResponse,
    pub create_account_request: crate::client_api_dtos::CreateAccountRequest,
    pub update_account_request: crate::client_api_dtos::UpdateAccountRequest,
    pub admin_role: crate::client_api_dtos::AdminRole,
    pub admin_role_list: crate::client_api_dtos::AdminRoleList,
    pub admin_role_response: crate::client_api_dtos::AdminRoleResponse,
    pub create_role_request: crate::client_api_dtos::CreateRoleRequest,
    pub update_role_request: crate::client_api_dtos::UpdateRoleRequest,
    pub admin_session: crate::client_api_dtos::AdminSession,
    pub admin_session_list: crate::client_api_dtos::AdminSessionList,
    pub admin_audit_row: crate::client_api_dtos::AdminAuditRow,
    pub admin_audit_list: crate::client_api_dtos::AdminAuditList,
    pub admin_server_settings: crate::client_api_dtos::AdminServerSettings,
    pub update_admin_server_settings_request:
        crate::client_api_dtos::UpdateAdminServerSettingsRequest,
    pub admin_revoke_response: crate::client_api_dtos::AdminRevokeResponse,
    pub pet_record: crate::client_api_dtos::PetRecord,
    pub conversation_summary: crate::ConversationSummary,
    pub conversation_list_entry: crate::ConversationListEntry,
    pub branch_record: crate::BranchRecord,
    pub message_record: crate::MessageRecord,
    pub run_response: crate::RunResponse,
    pub health_response: crate::HealthResponse,
    pub content_part: crate::ContentPart,
    pub known_content_part_type: crate::KnownContentPartType,
}

/// Deterministic, pretty-printed JSON Schema snapshot with a trailing newline.
pub fn schema_snapshot() -> Result<String, serde_json::Error> {
    let schema = SchemaSettings::draft2020_12()
        .for_serialize()
        .into_generator()
        .into_root_schema_for::<ClientApiTypeCatalog>();
    let mut schema = serde_json::to_value(schema)?;
    fix_serialized_null_fields(&mut schema);
    let mut snapshot = serde_json::to_string_pretty(&schema)?;
    snapshot.push('\n');
    Ok(snapshot)
}

/// Schemars required annotations remove null from an Option<T> schema. These
/// fields have a Serde default of None but are serialized as explicit null, so
/// restore that wire value and keep the property required.
fn fix_serialized_null_fields(schema: &mut serde_json::Value) {
    let serde_json::Value::Object(object) = schema else {
        if let serde_json::Value::Array(items) = schema {
            for item in items {
                fix_serialized_null_fields(item);
            }
        }
        return;
    };

    let mut required_null_fields = Vec::new();
    if let Some(properties) = object
        .get_mut("properties")
        .and_then(serde_json::Value::as_object_mut)
    {
        for (name, property) in properties {
            if property
                .get("default")
                .is_some_and(serde_json::Value::is_null)
            {
                add_null_schema(property);
                required_null_fields.push(name.clone());
            }
        }
    }
    if !required_null_fields.is_empty() {
        let required = object
            .entry("required")
            .or_insert_with(|| serde_json::Value::Array(Vec::new()));
        if let serde_json::Value::Array(required) = required {
            for name in required_null_fields {
                let name = serde_json::Value::String(name);
                if !required.contains(&name) {
                    required.push(name);
                }
            }
        }
    }

    for child in object.values_mut() {
        fix_serialized_null_fields(child);
    }
}

fn add_null_schema(schema: &mut serde_json::Value) {
    let current = std::mem::take(schema);
    let serde_json::Value::Object(mut fields) = current else {
        *schema = current;
        return;
    };
    match fields.get("type").cloned() {
        Some(serde_json::Value::String(type_name)) => {
            fields.insert("type".into(), serde_json::json!([type_name, "null"]));
            *schema = serde_json::Value::Object(fields);
        }
        Some(serde_json::Value::Array(mut types)) => {
            let null = serde_json::Value::String("null".into());
            if !types.contains(&null) {
                types.push(null);
            }
            fields.insert("type".into(), serde_json::Value::Array(types));
            *schema = serde_json::Value::Object(fields);
        }
        _ => {
            let default = fields.remove("default");
            let mut wrapped = serde_json::Map::new();
            wrapped.insert(
                "anyOf".into(),
                serde_json::json!([
                    serde_json::Value::Object(fields),
                    { "type": "null" }
                ]),
            );
            if let Some(default) = default {
                wrapped.insert("default".into(), default);
            }
            *schema = serde_json::Value::Object(wrapped);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ApiError, KnownContentPartType};
    use serde_json::json;

    const CHECKED_IN_SCHEMA: &str = include_str!("../../../schema/client-api.schema.json");
    const API_TYPES_SOURCE: &str = include_str!("../../../web/src/lib/api.ts");
    const GENERATED_TYPES_SOURCE: &str =
        include_str!("../../../web/src/lib/client-api.generated.ts");

    #[test]
    fn checked_in_schema_matches_the_rust_wire_types() {
        assert_eq!(schema_snapshot().unwrap(), CHECKED_IN_SCHEMA);
    }

    #[test]
    fn a_context_section_name_wire_string_matches_its_serde_name() {
        // Memory M024: the section enum carries its wire name twice, once as
        // the serde rename and once as the accessor. A drift between the two
        // would put a section on the wire under a name the contract cannot
        // type, so the two lists are checked against each other.
        use crate::client_api_dtos::BotContextSectionName;
        for section in [
            BotContextSectionName::Summary,
            BotContextSectionName::Continuity,
            BotContextSectionName::Outcomes,
            BotContextSectionName::Team,
            BotContextSectionName::BotMemory,
            BotContextSectionName::Episodes,
            BotContextSectionName::OwnerContext,
            BotContextSectionName::Procedures,
            BotContextSectionName::HarnessDevelopment,
            BotContextSectionName::Tail,
        ] {
            let serialized = serde_json::to_value(section).expect("the section serializes");
            assert_eq!(
                serialized,
                json!(section.wire_name()),
                "the serde name and the wire accessor agree"
            );
            assert_eq!(section.to_string(), section.wire_name());
        }
    }

    #[test]
    fn schema_preserves_required_nullable_wire_fields() {
        let schema: serde_json::Value = serde_json::from_str(&schema_snapshot().unwrap()).unwrap();
        let definitions = schema["$defs"]
            .as_object()
            .expect("schema definitions exist");
        for (definition, field) in [
            ("Conversation", "folder_id"),
            ("CodingImageStatus", "reference"),
            ("CodingRuntimeStatus", "helper_version"),
            ("CodingResultPart", "elapsed_seconds"),
        ] {
            let item = &definitions[definition];
            let property = &item["properties"][field];
            assert!(
                property["type"]
                    .as_array()
                    .is_some_and(|types| types.contains(&json!("null")))
                    || property["anyOf"].as_array().is_some_and(|variants| {
                        variants.iter().any(|variant| variant["type"] == "null")
                    }),
                "{definition}.{field} must accept serialized null: {property}"
            );
            assert!(
                item["required"]
                    .as_array()
                    .is_some_and(|required| required.contains(&json!(field))),
                "{definition}.{field} must remain required"
            );
        }
    }

    #[test]
    fn schema_covers_every_exported_api_type_alias() {
        let schema: serde_json::Value = serde_json::from_str(&schema_snapshot().unwrap()).unwrap();
        let definitions = schema
            .get("$defs")
            .or_else(|| schema.get("definitions"))
            .and_then(serde_json::Value::as_object)
            .expect("schema definitions exist");

        assert!(API_TYPES_SOURCE.contains("export type * from './client-api.generated';"));
        let imported_types = API_TYPES_SOURCE
            .split("import type {\n")
            .nth(1)
            .and_then(|block| block.split("\n} from './client-api.generated';").next())
            .expect("api.ts imports its wire DTOs from the generated module");
        let aliases: Vec<_> = imported_types
            .lines()
            .map(str::trim)
            .map(|name| name.trim_end_matches(','))
            .filter(|name| !name.is_empty())
            .collect();
        // Memory M024: this count is the inventory of wire DTOs the client
        // consumes. It is a deliberate tripwire: growing the list means the
        // client contract changed and the schema and the generated types have
        // to be regenerated with it.
        assert_eq!(
            aliases.len(),
            239,
            "update the API DTO inventory when api.ts changes (the list now holds {} aliases)",
            aliases.len()
        );
        for alias in aliases {
            assert!(
                definitions.contains_key(alias),
                "imported api.ts type {alias} is missing from the Rust schema"
            );
            let interface = format!("export interface {alias} ");
            let type_alias = format!("export type {alias} =");
            assert!(
                GENERATED_TYPES_SOURCE
                    .lines()
                    .any(|line| line.starts_with(&interface) || line.starts_with(&type_alias)),
                "generated TypeScript declaration for {alias} is missing"
            );
        }
    }
    #[test]
    fn schema_covers_inline_api_request_and_response_shapes() {
        let schema: serde_json::Value = serde_json::from_str(&schema_snapshot().unwrap()).unwrap();
        let definitions = schema
            .get("$defs")
            .or_else(|| schema.get("definitions"))
            .and_then(serde_json::Value::as_object)
            .expect("schema definitions exist");
        let inline_types = [
            "ApiCheckConnectionResponse",
            "ApiImportBundleResponse",
            "ApiRevokeAgentGrantResponse",
            "ApiResolveCapabilityRequestResponse",
            "ApiPromoteMemoryQuarantineResponse",
            "ApiRejectMemoryQuarantineResponse",
            "ApiEditMemoryQuarantineResponse",
            "ApiAgentTeamListResponse",
            "ApiAgentActivityResponse",
            "ApiBotCapabilityDeniedResponse",
            "ApiBotAutonomy",
            "ApiApplyMemoryProposalResponse",
            "ApiStatusResponse",
            "ApiAttachmentExtractionResponse",
            "ApiLibrarySaveResponse",
            "ApiBotMcpCapabilitiesPaused",
            "ApiEnabled",
            "ApiMcpConsent",
            "ApiBrowserProfileResetResponse",
            "ApiCodingWorkspaceDeletedResponse",
            "ApiCodingArtifactRemovedResponse",
            "ApiWebSearchResponse",
            "ApiLatestMessageResponse",
            "ApiConversationMessagesResponse",
            "ApiConversationQuestionsResponse",
            "ApiUnreadNotificationCountResponse",
            "ApiAgentMessagesEnvelope",
            "ApiAgentGrantsEnvelope",
            "ApiAgentAuditEnvelope",
            "ApiMemoryQuarantineEnvelope",
            "ApiWorkspaceInvalidationPayload",
            "ApiUploadErrorPayload",
            "ApiCreateFolderRequest",
            "ApiUpdateOrganizationRequest",
            "ApiAssignFolderRequest",
            "ApiSaveDraftRequest",
            "ApiImportBundleMode",
            "ApiImportBundleRequest",
            "ApiCreateConversationRequest",
            "ApiPluginToolCallRequest",
            "ApiPluginToolCallSource",
            "ApiPluginUiSessionRequest",
            "ApiRunTool",
            "ApiEditMessageRequest",
            "ApiGenerateMessageRequest",
            "ApiQuestionAnswersRequest",
            "ApiAgentQuestionAnswerRequest",
            "ApiCapabilityDecision",
            "ApiCapabilityRequestDecisionRequest",
            "ApiPromoteMemoryQuarantineRequest",
            "ApiRejectMemoryQuarantineRequest",
            "ApiWaiveTaskItemRequest",
            "ApiBotCapabilityRequest",
            "ApiTemporaryBotBudgetRequest",
            "ApiApplyMemoryProposalRequest",
            "ApiRejectMemoryProposalRequest",
            "ApiLibraryAssetSaveRequest",
            "ApiGrantBotMcpToolRequest",
            "ApiApproveMcpToolRequest",
            "ApiCodingRuntimeRollbackRequest",
            "ApiDeleteCodingWorkspaceFilesRequest",
            "ApiWebSearchRequest",
            "ApiCreateAgentGrantOptions",
            "ApiCreateAgentGrantRequest",
            "ApiEditMemoryQuarantineRequest",
            "ApiPatchLibraryAssetRequest",
            "ApiCreateCodingWorkspaceRequest",
            "ApiStartRunRequest",
            "ApiEmptyRequest",
        ];
        assert_eq!(
            inline_types.len(),
            69,
            "update the inline DTO inventory when api.ts changes"
        );
        for inline_type in inline_types {
            assert!(
                definitions.contains_key(inline_type),
                "inline api.ts request/response shape {inline_type} is missing from the Rust schema"
            );
            let interface = format!("export interface {inline_type} ");
            let type_alias = format!("export type {inline_type} =");
            assert!(
                GENERATED_TYPES_SOURCE
                    .lines()
                    .any(|line| line.starts_with(&interface) || line.starts_with(&type_alias)),
                "generated TypeScript declaration for inline shape {inline_type} is missing"
            );
        }
    }
    #[test]
    fn generation_schema_includes_coding_artifact_and_terminal_kinds() {
        let schema = schema_snapshot().unwrap();
        for kind in [
            "coding_artifact",
            "completed",
            "cancelled",
            "failed",
            "interrupted",
        ] {
            assert!(schema.contains(kind), "schema is missing event kind {kind}");
        }
    }

    #[test]
    fn api_error_retry_hint_is_optional_and_omitted_when_absent() {
        let original: ApiError = serde_json::from_value(json!({
            "version": 1,
            "code": "bad_request",
            "message": "Invalid request"
        }))
        .unwrap();
        assert_eq!(original.retry_after_ms, None);
        assert!(
            serde_json::to_value(&original)
                .unwrap()
                .get("retry_after_ms")
                .is_none()
        );

        let with_retry: ApiError = serde_json::from_value(json!({
            "version": 1,
            "code": "sandbox_busy",
            "message": "Try again",
            "retry_after_ms": 2000
        }))
        .unwrap();
        assert_eq!(with_retry.retry_after_ms, Some(2000));
        assert_eq!(
            serde_json::to_value(with_retry).unwrap()["retry_after_ms"],
            2000
        );
    }

    #[test]
    fn known_and_unknown_parts_round_trip_in_array_order() {
        let source = r#"[
            {"type":"text","text":"hello","format":"plain","metadata":{"x":1}},
            {"type":"future_part","future_field":{"nested":[1,true,null]}},
            {"type":"attachment","attachment_id":"att_fake","alt":"kept"}
        ]"#;
        let original: serde_json::Value = serde_json::from_str(source).unwrap();
        let parts = crate::parse_content_parts(source).unwrap();
        assert_eq!(parts.len(), 3);
        assert_eq!(
            parts[0].part_type,
            crate::ContentPartType::Known(KnownContentPartType::Text)
        );
        assert_eq!(
            parts[1].part_type,
            crate::ContentPartType::Unknown("future_part".into())
        );
        assert_eq!(parts[1].fields["future_field"]["nested"][1], true);
        assert_eq!(
            parts[2].part_type,
            crate::ContentPartType::Known(KnownContentPartType::Attachment)
        );
        let round_tripped: serde_json::Value =
            serde_json::from_str(&crate::encode_content_parts(&parts).unwrap()).unwrap();
        assert_eq!(round_tripped, original);
        assert_eq!(
            parts
                .iter()
                .map(|part| match &part.part_type {
                    crate::ContentPartType::Known(kind) => kind.as_str(),
                    crate::ContentPartType::Unknown(kind) => kind.as_str(),
                })
                .collect::<Vec<_>>(),
            ["text", "future_part", "attachment"]
        );
    }

    #[test]
    fn invalid_or_non_array_content_json_is_not_replaced_by_empty_parts() {
        assert!(crate::parse_content_parts("not json").is_none());
        assert!(crate::parse_content_parts("{\"type\":\"text\"}").is_none());
        assert!(crate::parse_content_parts("[]").unwrap().is_empty());
    }
}
