import { RECENT_LOAD_LIMIT } from './sidebar-preferences';

export type ApiError = {
  version: number;
  code: string;
  message: string;
  retry_after_ms?: number;
};
export type Health = { version: number; status: string };
export type Connection = {
  id: string;
  name: string;
  base_url: string;
  models_url: string | null;
  authentication_configured: boolean;
  send_opencode_session: boolean;
};
export type ConnectionInput = { name: string; base_url: string; models_url?: string; clear_models_url?: boolean; api_key_env?: string; api_key?: string; clear_credentials?: boolean; send_opencode_session?: boolean };
export type ImageCapability = 'allowed' | 'blocked' | 'unknown';
export type ThinkingCapability = {
  levels: string[];
  default: string | null;
  source: string;
};
export type Model = {
  id: string;
  owned_by: string | null;
  input_modalities?: string[];
  image_capability?: ImageCapability;
  capability_source?: 'owner' | 'env' | 'provider' | 'unknown';
  thinking?: ThinkingCapability;
};
export type Conversation = { id: string; title: string; created_at_ms: number; updated_at_ms: number; selected_branch_id: string; archived: boolean; pinned: boolean; folder_id: string | null; folder_name: string | null; instructions?: string | null; model_web_search?: boolean; model_ui?: boolean; model_plugins?: boolean; memory_enabled?: boolean; generating?: boolean };
export type Message = { id: string; conversation_id: string; branch_id: string; parent_id: string | null; role: string; content_json: string; created_at_ms: number };
export type Branch = { id: string; conversation_id: string; name: string; tip_message_id: string | null; created_at_ms: number };
export type ConversationDetail = { conversation: Conversation; messages: Message[]; branches: Branch[] };
export type SearchResult = { message_id: string; conversation_id: string; conversation_title: string; branch_id: string; branch_name: string; role: string; snippet: string; created_at_ms: number };
export type MemoryMode = 'project_only' | 'inherit_global' | 'off';
export type Folder = {
  id: string;
  name: string;
  created_at_ms: number;
  memory_mode: MemoryMode;
  pinned: boolean;
  icon: string;
  color: string;
  instructions: string | null;
};
export type FolderPatch = {
  name?: string;
  pinned?: boolean;
  icon?: string;
  color?: string;
  instructions?: string | null;
  memory_mode?: MemoryMode;
};
export type Draft = { conversation_id: string; content: string; updated_at_ms: number };
export type WidgetSnapshotRow = Record<string, string | number | boolean | null>;
export type WidgetSnapshot = {
  message_id: string;
  widget_id: string;
  spec_sha256: string;
  columns: string[];
  rows: WidgetSnapshotRow[];
  row_count: number;
  truncated: boolean;
  computed_at_ms: number;
};
export type WidgetSnapshotInput = {
  widget_id: string;
  spec_sha256: string;
  columns: string[];
  rows: WidgetSnapshotRow[];
  row_count: number;
  truncated: boolean;
};
export type AttachmentKind = 'image_png' | 'image_jpeg' | 'image_gif' | 'image_webp' | 'pdf' | 'text' | 'docx' | 'xlsx' | 'pptx' | 'opaque';
export type AttachmentExtractionState = 'ready' | 'text_unavailable' | 'failed' | 'unsupported';
export type AttachmentExtraction = {
  state: AttachmentExtractionState;
  page_count: number;
  char_count: number;
  chunk_count: number;
  truncated: boolean;
  page_anchors: boolean;
  error_code: string | null;
};
export type AttachmentSource = 'upload' | 'library';
export type Attachment = {
  id: string;
  name: string;
  media_type: string;
  bytes: number;
  sha256: string;
  kind?: AttachmentKind;
  extraction?: AttachmentExtraction | null;
  /** Library M001: a chip reusing a saved file is never deleted with the chip. */
  source?: AttachmentSource;
};
export type AttachmentMeta = Attachment & { extraction: AttachmentExtraction | null };
export type AttachmentStorage = {
  objects: number;
  bytes: number;
  oldest_ms: number | null;
  limit_objects: number;
  limit_bytes: number;
};
export type AttachmentCapabilityValue = 'images_allowed' | 'images_blocked';

/** M004: a loopback MCP Apps plugin summary from the server registry. */
export type PluginSummary = {
  id: string;
  name: string;
  url: string;
  enabled: boolean;
  connected: boolean;
  tool_count: number;
  last_error_class: string | null;
};
export type PluginCsp = {
  connect_domains?: string[];
  resource_domains?: string[];
  frame_domains?: string[];
  connectDomains?: string[];
  resourceDomains?: string[];
  frameDomains?: string[];
};
export type PluginToolUi = {
  resource_id: string;
  resource_uri: string;
  csp?: PluginCsp;
  permissions?: string[];
  prefers_border?: boolean;
  domain?: string | null;
};
/** MCP tool safety hints; every field is optional and advisory. */
export type PluginToolAnnotations = {
  readOnlyHint?: boolean;
  destructiveHint?: boolean;
  idempotentHint?: boolean;
  openWorldHint?: boolean;
};
export type PluginTool = {
  name: string;
  namespaced_name: string;
  description: string;
  input_schema: unknown;
  visibility: string[];
  ui?: PluginToolUi;
  annotations?: PluginToolAnnotations;
};
export type PluginTools = { plugin: PluginSummary; tools: PluginTool[] };
export type PluginUiSession = {
  token: string;
  proxy_url: string;
  csp: PluginCsp;
  permissions: string[];
  resource_uri: string;
  resource_id: string;
  expires_at_ms: number;
};
export type PluginCallContent = { type: string; text?: string };
export type PluginCallResult = {
  content: PluginCallContent[];
  structuredContent?: { [key: string]: unknown } | null;
  _meta?: { [key: string]: unknown } | null;
  isError?: boolean;
};
export type PluginAddInput = { id: string; name: string; url: string; enabled: boolean };
export type PluginPatchInput = { name?: string; enabled?: boolean };

/** M004: the persisted `{type:"widget"}` message part (HTML is never stored). */
export type WidgetPart = {
  type: 'widget';
  widget_id: string;
  plugin_id: string;
  resource_uri: string;
  tool_call_id: string;
  tool_name: string;
  input: Record<string, unknown>;
  content_text: string;
  structured_content: unknown;
  meta: Record<string, unknown>;
  ui_meta: { prefers_border?: boolean; domain?: string; csp?: PluginCsp };
};

export type WebEvidence = { id: string; conversation_id: string; title: string; url: string; snippet: string; trust: string; content_snapshot: string | null; snapshot_sha256: string | null; created_at_ms: number; fetched_at_ms: number | null };
export type EggsearchProviderStatus = { id: string; status: string; consecutive_failures: number; recent_failure_class: string | null; recent_failure_message: string | null };
export type EggsearchStatus = {
  enabled: boolean; configured: boolean; message: string; configuration_error: string | null;
  endpoint: string | null; server_name: string | null; server_version: string | null; protocol: string | null; tools: string[];
  readiness?: 'ready' | 'cached' | 'degraded' | 'unavailable'; cache_age_ms?: number | null;
  last_probe_ms?: number | null; last_ok_at_ms?: number | null; last_error?: string | null;
  providers?: EggsearchProviderStatus[]; provider_status_error?: string | null;
};
export type WebSearchTier = 'standard' | 'thorough';
export type CodingRuntimeState = 'unsupported' | 'not_installed' | 'verifying' | 'ready' | 'updating' | 'error';
export type CodingRuntimeIssue = { code: string; message: string };
export type CodingRuntimeStatus = {
  supported: boolean;
  setup_state: CodingRuntimeState;
  helper_version: string | null;
  containerization_commit: string | null;
  kernel_version: string | null;
  initfs_version: string | null;
  image_store_ok: boolean;
  active_helpers: number;
  bytes: number;
  current: string | null;
  versions: string[];
  issues: CodingRuntimeIssue[];
  last_error: string | null;
  os_version: string;
  /** Coding M003: the pinned coding image, reported only once it is installed. */
  image_reference?: string | null;
  image_digest?: string | null;
  /**
   * Coding M004: the loopback sandbox origin that serves preview grants, for
   * example `http://127.0.0.1:4175`. The preview route returns a URL relative
   * to this origin. Absent or null when the server cannot preview.
   */
  preview_origin?: string | null;
};

/** Coding M002: one opaque local workspace. The API never returns a host path. */
export type CodingWorkspaceState = 'creating' | 'stopped' | 'running' | 'error' | 'deleting' | 'deleted';
export type CodingWorkspace = {
  id: string;
  title: string;
  state: CodingWorkspaceState;
  conversation_id: string | null;
  runtime_version: string | null;
  bytes: number;
  bytes_measured_at_ms: number | null;
  created_at_ms: number;
  last_used_at_ms: number;
  deleted_at_ms: number | null;
  last_error: string | null;
  /** True while a start, stop, probe, measure or file operation holds the workspace. */
  active: boolean;
};
export type CodingWorkspaceList = { workspaces: CodingWorkspace[] };
export type CodingWorkspaceFileKind = 'file' | 'dir' | 'symlink';
export type CodingWorkspaceFileEntry = {
  name: string;
  kind: CodingWorkspaceFileKind;
  bytes: number;
  modified_at_ms: number | null;
};
export type CodingWorkspaceFiles = {
  /** The relative directory that was listed; `''` is the workspace root. */
  path: string;
  entries: CodingWorkspaceFileEntry[];
  truncated: boolean;
};
export type CodingWorkspaceFilesDeleteFailure = { path: string; code: string };
export type CodingWorkspaceFilesDeleteResult = {
  deleted: string[];
  failed: CodingWorkspaceFilesDeleteFailure[];
};
export type CodingWorkspaceStorage = { live: number; running: number; deleted: number; bytes: number };
/**
 * `POST /api/v1/coding/workspaces/{id}/probe` starts `/bin/sh` in the VM, writes and reads
 * `/workspace/.eggui-probe`, and returns the refreshed workspace row plus the probe result.
 */
export type CodingWorkspaceProbeResult = {
  ok: boolean;
  verified: boolean;
  bytes: number;
  duration_ms: number;
};
export type CodingWorkspaceProbe = CodingWorkspace & { probe: CodingWorkspaceProbeResult };

/** The workspace limits inside the `coding` settings block. */
export type CodingWorkspaceSettings = {
  coding_workspace_ttl_days?: number;
  coding_max_workspaces?: number;
  coding_max_running_workspaces?: number;
  coding_idle_stop_minutes?: number;
  coding_workspace_cpus?: number;
  coding_workspace_memory_mb?: number;
  coding_workspace_home_mb?: number;
};

/** Coding M003: how the chat agent delegates a build to CodeGG inside the VM. */
export type CodingNetworkMode = 'allow' | 'proxy' | 'offline';
export type CodingDelegationSettings = {
  /** Empty means the conversation's model; otherwise `<connection_id>::<model_id>`. */
  coding_model?: string;
  coding_agent?: string;
  coding_network_mode?: CodingNetworkMode;
  coding_proxy_url?: string;
  coding_turn_timeout_seconds?: number;
  coding_max_calls_per_run?: number;
};

/** The pinned coding image as reported inside the `coding` settings block. */
export type CodingImageStatus = {
  reference: string | null;
  digest: string | null;
  size_bytes: number;
  pinned: boolean;
};

/**
 * Coding M003: the bounded result of one `build_software` call, stored as a
 * message part. Every field is untrusted text and is bounded again in the UI.
 */
export type CodingResultPart = {
  type: 'coding_result';
  workspace_id: string;
  workspace_title: string;
  summary: string;
  summary_truncated: boolean;
  changed_files: string[];
  changed_files_total: number | null;
  changed_files_truncated: boolean;
  artifacts: string[];
  artifacts_truncated: boolean;
  elapsed_seconds: number | null;
  warnings: string[];
  warnings_truncated: boolean;
};

/** Coding M004: one persisted deliverable shown as an artifact card. */
export type CodingArtifactKind = 'html' | 'image' | 'pdf' | 'file' | 'archive';
export type CodingArtifactPart = {
  type: 'coding_artifact';
  artifact_id: string;
  attachment_id: string;
  /** Null once the Library asset was purged; the card shows the removed state. */
  library_asset_id: string | null;
  /** Null once the workspace was deleted; preview is unavailable, download is not. */
  workspace_id: string | null;
  workspace_title: string;
  title: string;
  kind: CodingArtifactKind;
  bytes: number;
  entrypoint: boolean;
  previewable: boolean;
};

/** Attachments M005: the four formats `write_document` can produce. */
export type DocumentFormat = 'docx' | 'xlsx' | 'pptx' | 'md';

/**
 * Attachments M005: one generated document, stored as a message part. Every
 * field is untrusted text and is bounded again in the UI. `library_asset_id`
 * is null once the Library asset was purged; download still works while the
 * attachment exists.
 */
export type DocumentPart = {
  type: 'document';
  attachment_id: string;
  library_asset_id: string | null;
  name: string;
  media_type: string;
  bytes: number;
  format: DocumentFormat;
  title: string;
  warnings: string[];
};

/** Coding M004: a one-hour preview grant on the sandbox origin. */
export type CodingPreviewGrant = {
  /** Relative to `origin`, for example `/preview/<token>/`. */
  url: string;
  /**
   * The loopback sandbox origin advertised with the grant. Empty when a server
   * does not state it; the runtime status fallback is used then.
   */
  origin: string;
  expires_at_ms: number;
};

export type ToolCategoryName =
  | 'search'
  | 'attachments'
  | 'memory'
  | 'scheduling'
  | 'bots'
  | 'coding'
  | 'documents'
  | 'workspace'
  | 'browser'
  | 'mcp'
  | 'plugins'
  | 'questions';
export type ToolCapabilityName = 'read' | 'write' | 'execute' | 'network' | 'egress';
export type ToolSurfaceName = 'chat' | 'scheduled' | 'bot' | 'deep_research' | 'agent';
export type ToolRow = {
  id: string;
  name: string;
  description: string;
  category: ToolCategoryName;
  capability: ToolCapabilityName;
  surfaces: ToolSurfaceName[];
  default_enabled: boolean;
  enabled: boolean;
  available: boolean;
  effective: boolean;
  unavailable_reason: string | null;
  managed_by: string | null;
};
export type McpToolState = 'approved' | 'quarantined' | 'changed';
export type McpServerTool = {
  name: string;
  state: McpToolState;
  changed: boolean;
  approved_at_ms: number | null;
};
export type McpServerSummary = {
  id: string;
  name: string;
  transport: 'stdio' | 'http';
  enabled: boolean;
  command: string | null;
  args: string[];
  url: string | null;
  /** Never the value; the values are write-only. */
  has_env: boolean;
  has_headers: boolean;
  status: 'disconnected' | 'connecting' | 'ready' | 'failed';
  last_error: string | null;
  tool_count: number;
  approved_count: number;
  tools: McpServerTool[];
};
export type McpPayload = { available: boolean; enabled: boolean; servers: McpServerSummary[] };
export type McpReviewTool = {
  name: string;
  description: string;
  input_schema: unknown;
  metadata_hash: string;
  state: McpToolState;
  approved_at_ms: number | null;
  changed: boolean;
};
export type McpReview = { server_id: string; tools: McpReviewTool[] };
export type McpServerInput = {
  id: string;
  name: string;
  transport: 'stdio' | 'http';
  command?: string;
  args?: string[];
  env?: Record<string, string>;
  url?: string;
  headers?: Record<string, string>;
  enabled?: boolean;
};
export type McpServerPatch = {
  name?: string;
  command?: string;
  args?: string[];
  url?: string;
  env?: Record<string, string>;
  headers?: Record<string, string>;
  enabled?: boolean;
};
export type ToolList = {
  tools: ToolRow[];
  effective: number;
  overrides: number;
  mcp: McpPayload;
};

export type AppSettings = {
  web_search_enabled: boolean;
  /** A001: allow up to three labelled weak cards when no strong evidence remains. */
  web_search_degraded_fallback?: boolean;
  /** A001: allow at most two public, policy-checked fetches outside run search results. */
  web_search_allow_unlisted_fetch?: boolean;
  memory_enabled: boolean;
  memory_auto_capture: boolean;
  memory_sensitive_auto_capture: boolean;
  web_search_max_tier: WebSearchTier;
  web_search_standard_deadline_seconds: number;
  web_search_thorough_deadline_seconds: number;
  deep_research_deadline_seconds: number;
  web_search_resolver_domains?: string;
  web_search_subagent_enabled: boolean;
  web_search_subagent_model: string;
  web_search_subagent_max_global: number;
  web_search_subagent_max_per_run: number;
  attachment_capabilities?: Record<string, AttachmentCapabilityValue>;
  attachment_tools_enabled?: boolean;
  /** Integration M014: the browser master switch, default off. */
  browser_enabled?: boolean;
  browser_headed?: boolean;
  browser_attach_live?: boolean;
  browser_allowed_hosts?: string[];
  browser_installed?: string | null;
  browser_busy?: boolean;
  scheduled_tasks_enabled?: boolean;
  scheduled_task_model_creation?: boolean;
  task_notifications_enabled?: boolean;
  timezone?: string | null;
  coding?: { enabled: boolean; runtime: CodingRuntimeStatus } & CodingWorkspaceSettings & CodingDelegationSettings & {
    coding_image?: CodingImageStatus;
  };
  coding_enabled?: boolean;
  /** Coding M002 workspace limits; the server also mirrors them inside `coding`. */
  coding_workspace_ttl_days?: number;
  coding_max_workspaces?: number;
  coding_max_running_workspaces?: number;
  coding_idle_stop_minutes?: number;
  coding_workspace_cpus?: number;
  coding_workspace_memory_mb?: number;
  coding_workspace_home_mb?: number;
  /** Coding M003 delegation settings; the server also mirrors them inside `coding`. */
  coding_model?: string;
  coding_agent?: string;
  coding_network_mode?: CodingNetworkMode;
  coding_proxy_url?: string;
  coding_turn_timeout_seconds?: number;
  coding_max_calls_per_run?: number;
};

export type ScheduledTaskKind = 'once' | 'hourly' | 'daily' | 'weekdays' | 'weekly' | 'monthly';
export type ScheduledTaskState = 'active' | 'paused' | 'needs_attention' | 'completed';
export type ScheduledTaskTrigger = 'schedule' | 'manual' | 'catch_up';
export type ScheduledTaskRunStatus = 'running' | 'completed' | 'failed' | 'cancelled' | 'interrupted' | 'skipped';
export type ScheduledTaskNotificationMode = 'model_decides' | 'always';
export type ScheduledTask = {
  id: string;
  title: string;
  instructions: string;
  conversation_id: string | null;
  schedule_kind: ScheduledTaskKind;
  timezone: string;
  minute_of_hour: number | null;
  time_of_day_minutes: number | null;
  weekday_mask: number | null;
  day_of_month: number | null;
  once_at_ms: number | null;
  end_at_ms: number | null;
  next_run_at_ms: number | null;
  state: ScheduledTaskState;
  pause_reason: string | null;
  model_connection_id: string;
  model_id: string;
  web_search: boolean;
  notification_mode: ScheduledTaskNotificationMode;
  consecutive_failures: number;
  run_count: number;
  last_run_at_ms: number | null;
  last_success_at_ms: number | null;
  created_at_ms: number;
  updated_at_ms: number;
  schedule_summary: string;
};
export type ScheduledTaskRun = {
  id: string;
  task_id: string;
  scheduled_for_ms: number;
  trigger: ScheduledTaskTrigger;
  status: ScheduledTaskRunStatus;
  conversation_id: string | null;
  run_id: string | null;
  started_at_ms: number;
  finished_at_ms: number | null;
  timezone: string;
  instructions_snapshot: string;
  findings: string | null;
  error_code: string | null;
  error_message: string | null;
  missed_count: number;
  created_at_ms: number;
};
export type ScheduledTaskInput = {
  title: string;
  instructions: string;
  conversation_id?: string | null;
  schedule_kind: ScheduledTaskKind;
  timezone?: string | null;
  time?: string | null;
  weekdays?: number[] | null;
  day_of_month?: number | null;
  in_minutes?: number | null;
  start_date?: string | null;
  end_date?: string | null;
  model_connection_id: string;
  model_id: string;
  web_search?: boolean;
  notification_mode?: ScheduledTaskNotificationMode;
};
export type ScheduledTaskPatch = Partial<ScheduledTaskInput> & { state?: 'active' | 'paused' };
export type NotificationRecord = {
  seq: number;
  id: string;
  kind: 'task' | 'failure' | 'system';
  task_id: string | null;
  task_run_id: string | null;
  conversation_id: string | null;
  run_id: string | null;
  title: string;
  body: string;
  source_url: string | null;
  dedupe_key: string | null;
  created_at_ms: number;
  read_at_ms: number | null;
  task_title: string | null;
};
export type BotState = 'active' | 'paused' | 'retired';
export type BotOnboarding = 'pending' | 'complete';
/** Bots M003: why a wake exists. `owner` is recorded on the owner's own run. */
export type BotWakeTrigger =
  | 'timer'
  | 'standing'
  | 'task'
  | 'notification'
  | 'owner'
  | 'manual'
  | 'dream';
/** Bots M003: a wake has exactly one terminal outcome. */
export type BotWakeState =
  | 'queued'
  | 'claimed'
  | 'running'
  | 'completed'
  | 'failed'
  | 'cancelled'
  | 'skipped';
export type BotWakeRecord = {
  id: string;
  bot_id: string;
  trigger: BotWakeTrigger;
  reason: string;
  state: BotWakeState;
  scheduled_for_ms: number;
  claimed_at_ms: number | null;
  started_at_ms: number | null;
  /**
   * Bots M009: the dispatch refreshes this every 60 s while the wake runs, so
   * it is the newest evidence that the run is alive. A pre-M009 server omits
   * the field; readers fall back to `started_at_ms`.
   */
  heartbeat_at_ms?: number | null;
  finished_at_ms: number | null;
  run_id: string | null;
  error_code: string | null;
  error_message: string | null;
  created_at_ms: number;
};
/** Bots M011: what makes a check wake the bot. */
export type BotCheckCondition = 'nonzero' | 'changed' | 'always';
export type BotCheckState = 'active' | 'paused';
/** Bots M011: a run has exactly one outcome; only `matched` enqueues a wake. */
export type BotCheckOutcome = 'matched' | 'quiet' | 'failed' | 'skipped';
/**
 * Bots M011: one deterministic script run. The excerpt is bounded by the
 * server; the digest identifies the output without carrying it in the brief.
 */
export type BotCheckRun = {
  id: string;
  check_id: string;
  started_at_ms: number;
  finished_at_ms: number | null;
  exit_code: number | null;
  output_digest: string | null;
  output_excerpt: string | null;
  outcome: BotCheckOutcome;
  wake_id: string | null;
  error_code: string | null;
  error_message: string | null;
};
/**
 * Bots M011: a script the bot owns and EggUI runs in its offline check VM.
 * The script text is read-only in the owner UI; the bot edits it through its
 * `bot_check` tool. `last_run` is the newest run row, or null before any run.
 */
export type BotCheck = {
  id: string;
  bot_id: string;
  name: string;
  script_path: string;
  interval_seconds: number;
  condition: BotCheckCondition;
  state: BotCheckState;
  next_run_at_ms: number | null;
  last_run_at_ms: number | null;
  last_exit_code: number | null;
  last_output_digest: string | null;
  consecutive_failures: number;
  created_at_ms: number;
  updated_at_ms: number;
  script: string | null;
  last_run: BotCheckRun | null;
};
export type BotCheckPatch = {
  name?: string;
  script?: string;
  interval_seconds?: number;
  condition?: BotCheckCondition;
  state?: BotCheckState;
};
/** A002: an agent is a bot-root, lead or subagent in a local hierarchy. */
export type AgentKind = 'main' | 'lead' | 'subagent';
export type AgentLifetime = 'persistent' | 'ephemeral';
export type AgentState = 'provisioning' | 'active' | 'paused' | 'blocked' | 'retired' | 'archived' | 'deleted';
export type AgentRecord = {
  id: string; bot_id: string | null; kind: AgentKind; parent_agent_id: string | null; depth: number;
  lifetime: AgentLifetime; state: AgentState; name: string; instructions: string | null;
  conversation_id: string | null; folder_id: string | null; workspace_id: string | null;
  model_connection_id: string | null; model_id: string | null; slot_budget: number;
  daily_token_budget: number; created_at_ms: number; updated_at_ms: number;
  retired_at_ms: number | null; archived_at_ms: number | null; superseded_by: string | null;
  unread_count?: number; spent_tokens_today?: number; blockers?: string[];
};
export type AgentGrantRecord = { id: string; agent_id: string; capability: string; scope: Record<string, unknown> | null; granted_by_agent_id: string | null; granted_at_ms: number; expires_at_ms: number | null; revoked_at_ms: number | null };
export type AgentAuditEntry = { id: string; agent_id: string; group_id: string | null; run_id: string | null; kind: string; capability: string | null; server_id: string | null; tool_id: string | null; outcome: string; detail_json: string | null; created_at_ms: number };
export type MemoryQuarantineItem = { id: string; title: string; content: string; kind: string; origin: string; status: string; confidence: number; evidence_role: string; created_at_ms: number; updated_at_ms: number };
export type AgentMemoryEpisode = { id: string; agent_id: string; scope: MemoryScope; folder_id: string | null; conversation_id: string | null; group_id: string | null; title: string; summary: string; source: 'task' | 'wake' | 'chat' | 'import'; started_at_ms: number; ended_at_ms: number; through_message_id: string | null; created_at_ms: number };
export type AgentMemorySummaryNode = { id: string; agent_id: string; scope: MemoryScope; folder_id: string | null; parent_id: string | null; level: number; title: string; summary: string; through_message_id: string | null; version: number; updated_at_ms: number };
export type AgentMemoryBundle = { agent_id: string; folder_id: string | null; lifetime: AgentLifetime; state: AgentState; read_only: boolean; memories: MemoryItem[]; episodes: AgentMemoryEpisode[]; nodes: AgentMemorySummaryNode[] };
export type ActiveAgentGroup = { id: string; title: string; state: string };
export type AgentTreeNode = AgentRecord & { slots_used: number; slots_available: number; active_group: ActiveAgentGroup | null; last_activity_at_ms: number; children: AgentTreeNode[] };
export type AgentDetail = { agent: AgentTreeNode; groups: TaskGroupRecord[] };
export type AgentTeamLead = { id: string; name: string; kind: string; state: string; group_id: string | null; group_title: string | null; members: number; open_items: number };
export type AgentTeamAgent = { id: string; name: string; kind: string; state: string; parent_agent_id: string | null; slot_budget: number; slots_used: number };
export type AgentTeamGroup = { id: string; title: string; state: string; goal: string; lead_agent_id: string | null; item_count: number; open_items: number };
export type AgentTeam = {
  root_agent_id: string; root_name: string;
  bot_id: string | null; bot_name: string | null;
  autonomous: boolean; state: string;
  slot_budget: number; slots_used: number;
  daily_token_budget: number; spent_tokens_today: number;
  leads: AgentTeamLead[]; agents: AgentTeamAgent[]; groups: AgentTeamGroup[];
};
export type AgentActivityEntry = { id: string; at_ms: number; kind: 'grant' | 'revoke' | 'lifecycle' | 'audit' | 'work' | 'message'; summary: string; detail: string | null };
export type BotCapabilitySummary = {
  bot_id: string; autonomous: boolean;
  servers: { id: string; name: string; enabled: boolean }[];
  denied: { capability: string; created_at_ms: number }[];
  granted: { capability: string; granted_at_ms: number }[];
};
export type NewAgent = { parent_agent_id: string; name: string; kind?: 'lead' | 'subagent'; lifetime?: AgentLifetime; instructions?: string | null; slot_budget?: number; daily_token_budget?: number; model_connection_id?: string | null; model_id?: string | null };
export type AgentPatch = { name?: string; instructions?: string | null; slot_budget?: number; daily_token_budget?: number; model_connection_id?: string | null; model_id?: string | null };
export type TaskGroupState = 'proposed' | 'active' | 'paused' | 'blocked' | 'review' | 'done' | 'archived' | 'cancelled' | 'failed';
export type TaskItemState = 'proposed' | 'queued' | 'running' | 'blocked' | 'review' | 'done' | 'cancelled' | 'failed';
export type TaskGroupRecord = { id: string; lead_agent_id: string; parent_group_id: string | null; title: string; goal: string; state: TaskGroupState; priority: number; budget_tokens: number; spent_tokens: number; deadline_ms: number | null; repurposed_from_group_id: string | null; created_at_ms: number; updated_at_ms: number };
export type NewTaskGroup = { id?: string; lead_agent_id: string; parent_group_id?: string | null; title: string; goal: string; priority?: number; budget_tokens?: number; deadline_ms?: number | null };
export type TaskGroupPatch = { title?: string; goal?: string; priority?: number; budget_tokens?: number; deadline_ms?: number | null };
export type TaskItemRecord = { id: string; group_id: string; parent_item_id: string | null; title: string; goal: string; acceptance: string; state: TaskItemState; assignee_agent_id: string | null; budget_tokens: number; spent_tokens: number; deadline_ms: number | null; result_json: string | null; verification: 'unverified' | 'verified' | 'rejected'; verified_by_agent_id: string | null; blocked_reason: string | null; attempts: number; created_at_ms: number; updated_at_ms: number; verified_at_ms: number | null; waived_by_owner: boolean };
export type NewTaskItem = { id?: string; parent_item_id?: string | null; title: string; goal: string; acceptance: string; assignee_agent_id?: string | null; budget_tokens?: number; deadline_ms?: number | null };
export type TaskItemPatch = { title?: string; goal?: string; acceptance?: string; state?: TaskItemState; assignee_agent_id?: string | null; budget_tokens?: number; deadline_ms?: number | null; blocked_reason?: string | null; result_json?: string | null };
export type AgentTaskEvent = { id: string; group_id: string; item_id: string | null; agent_id: string | null; kind: string; body: string; run_id: string | null; created_at_ms: number };
export type TaskGroupRollup = { total_items: number; done_items: number; blocked_items: number; active_items: number; spent_tokens: number; budget_tokens: number };
export type TaskGroupDetail = { group: TaskGroupRecord; items: TaskItemRecord[]; events: AgentTaskEvent[]; rollup: TaskGroupRollup };
export type AgentUsageRollup = { root_agent_id: string; day: string; input_tokens: number; output_tokens: number; cached_tokens: number; calls: number };
export type AgentNoteRecord = { id: string; author_agent_id: string; subject_agent_id: string; body: string; tags: string; created_at_ms: number; updated_at_ms: number };
export type BlackboardEntryRecord = { id: string; group_id: string; author_agent_id: string; kind: 'finding' | 'claim' | 'decision' | 'question' | 'artifact' | 'status'; title: string; body: string; tags: string; status: 'open' | 'resolved' | 'superseded'; created_at_ms: number; updated_at_ms: number };
export type OwnerQueueItem = { id: string; kind: string; group_id: string | null; group_title: string | null; item_id: string | null; agent_id: string | null; reason: string; created_at_ms: number; question_id?: string; approval_id?: string; bot_id?: string; server_id?: string; capability?: string; scope?: string | null; expires_at_ms?: number | null; expected_updated_at_ms?: number; title?: string; content?: string };
/** `budget` and `slots` change one allocation without a lifecycle side effect. */
export type OwnerLifecycleAction = 'pause' | 'resume' | 'activate' | 'archive' | 'restore' | 'delete' | 'repurpose' | 'supersede' | 'move' | 'budget' | 'slots';
export type OwnerLifecycleRequest = { action: OwnerLifecycleAction; reason: string; new_goal?: string; budget?: number; slot_budget?: number; new_parent_agent_id?: string; new_group_id?: string };
export type AgentMessageRecord = { id: string; from_agent_id: string; to_agent_id: string; group_id: string | null; item_id: string | null; kind: string; body: string; status: string; created_at_ms: number; read_at_ms: number | null; answered_at_ms: number | null };
export type CutRequest = { root_agent_id: string; reason: string };
export type CutPlanRequest = { request_message_id: string; plan: string };
export type CutDecisionRequest = { root_agent_id: string; request_message_id: string; decision: 'approve' | 'force'; selected_agent_ids?: string[] };
export type AgentLifecycleResult = { agent?: AgentRecord; group?: TaskGroupRecord; item?: TaskItemRecord; agent_id?: string; deleted?: boolean };
export type CreateAgentNote = { author_agent_id: string; body: string; tags?: string };
export type UpdateAgentNote = { actor_agent_id: string; body: string; tags?: string };
export type CreateBlackboardEntry = { author_agent_id: string; kind: BlackboardEntryRecord['kind']; title: string; body: string; tags?: string };
export type UpdateBlackboardEntry = { actor_agent_id: string; kind: BlackboardEntryRecord['kind']; title: string; body: string; tags?: string; status: BlackboardEntryRecord['status'] };

export type BotRecord = {
  id: string;
  name: string;
  icon: string;
  color: string;
  conversation_id: string;
  folder_id: string;
  instructions: string | null;
  onboarding: BotOnboarding;
  state: BotState;
  pause_reason: string | null;
  created_at_ms: number;
  updated_at_ms: number;
  retired_at_ms: number | null;
  unread_count: number;
  last_activity_at_ms: number | null;
  /**
   * Bots M002: the per-local-day token allowance. These fields are optional so
   * a web build still renders against a pre-M002 server.
   */
  daily_token_budget?: number;
  /** Extra allowance while `temp_budget_until_ms > now`; never cumulative across days. */
  temp_budget_extra?: number;
  /** The next local midnight when a temporary increase is active. */
  temp_budget_until_ms?: number | null;
  /** Charged tokens today: input + output. Cached tokens are recorded, not charged. */
  usage_today?: number;
  /** `daily_token_budget` plus an active temporary increase. */
  allowance_today?: number;
  /** `max(0, allowance_today - usage_today)`. */
  remaining_today?: number;
  /** A system pause because today's allowance is spent. */
  budget_paused?: boolean;
  /**
   * Bots M003: the wake schedule and its daily cap. Every field is optional so
   * a web build still renders against a pre-M003 server.
   */
  /** The next scheduled wake; null or absent when none is scheduled. */
  next_wake_at_ms?: number | null;
  /** The per-local-day cap on wakes (1..288); a new bot starts at 288. */
  wake_cap_per_day?: number;
  /** Wakes started today, in the bot's local day. */
  wakes_today?: number;
  /** A wake is claimed or running right now. */
  wake_running?: boolean;
  /**
   * Wake pacing: consecutive wakes that did no work. Zero (or absent, on a
   * server before the field) means no backoff is applied to the next check.
   */
  idle_wake_streak?: number;
  budget?: Record<string, unknown> | null;
  /**
   * Bots M004: continuity and dreaming. Every field is optional so a web build
   * still renders against a pre-M004 server; a missing value means the server
   * does not model it yet and the panel falls back to the defaults.
   */
  /** The installed continuity note's version; 0 when there is none. */
  continuity_version?: number;
  /** The local hour (0..23) of the daily dream wake; the server default is 3. */
  dream_hour?: number;
  /** When a dream last completed; null or absent when none has run. */
  last_dream_at_ms?: number | null;
  /** The installed rolling summary's version; 0 when there is none. */
  summary_version?: number;
  summary_updated_at_ms?: number | null;
  /** The newest message the summary covers. */
  summary_through_message_id?: string | null;
  /**
   * Bots M007: calls today whose provider reported no usage. They are recorded
   * in the ledger with zero tokens and cannot be charged. Optional so a web
   * build still renders against a pre-M007 server.
   */
  unmetered_today?: number;
  /**
   * Memory M009: extraction tokens charged to this bot today, and how many
   * extraction calls they came from. They are already included in
   * `usage_today`; these fields only break the memory share out. Optional so a
   * web build still renders against a pre-M009 server.
   */
  memory_work_tokens_today?: number;
  memory_work_calls_today?: number;
  /**
   * Bots M010: the explicit provider binding a wake uses. The pair is either
   * both set or both null; a connection id and a model id are not secrets.
   * Optional so a web build still renders against a pre-M010 server.
   */
  model_connection_id?: string | null;
  model_id?: string | null;
  /**
   * The bot's newest wake failed on its provider connection. The sidebar shows
   * a warning symbol for it. Optional so a web build still renders against a
   * server that does not model it yet.
   */
  connection_problem?: boolean;
  /** The provider error code behind that failure. */
  connection_error?: string | null;
  /** The bot has work in flight: a wake, or a scheduled task run in its chat. */
  running_work?: boolean;
  /** The bot asked the owner a question and is waiting for the answer. */
  pending_question?: boolean;
};
/**
 * Bots M004: the continuity payload behind the Settings memory panel. It is
 * internal context, never an entry in the bot's conversation.
 */
export type BotContinuity = {
  bot_id: string;
  continuity: string | null;
  continuity_version: number;
  /**
   * Bots M012: the note the current one replaced, with the instant it was
   * written, and how many rewrites the shrink guard refused. Optional so a web
   * build still renders against a pre-M012 server.
   */
  previous_continuity?: string | null;
  previous_continuity_at_ms?: number | null;
  continuity_refusals?: number;
  last_dream_at_ms: number | null;
  dream_hour: number;
  summary_version: number;
  summary_updated_at_ms: number | null;
  summary_through_message_id: string | null;
};
/** Bots M008: the bounded section the composed context uses. */
export type BotContextSectionName =
  | 'summary'
  | 'continuity'
  | 'outcomes'
  | 'tail'
  | 'memory';
/** One section's measured size against its cap; `truncated` marks an explicit cut. */
export type BotContextSection = {
  section: BotContextSectionName;
  bytes: number;
  cap_bytes: number;
  truncated: boolean;
  detail: string;
};
/**
 * Bots M008: a read-only preview of the composed context the bot's next turn
 * receives. It is assembled for inspection and never stored as a message.
 */
export type BotContextPreview = {
  bot_id: string;
  /** Bots M012: the wake profile carries the outcomes section. */
  context_profile: 'chat' | 'wake';
  total_bytes: number;
  budget_bytes: number;
  sections: BotContextSection[];
  summary_version: number | null;
  continuity_version: number;
  memory_items: { id: string; title: string; kind: string }[];
  tail_messages: number;
};
export type BotPatch = Partial<
  Pick<
    BotRecord,
    | 'name'
    | 'icon'
    | 'color'
    | 'instructions'
    | 'daily_token_budget'
    | 'temp_budget_extra'
    | 'wake_cap_per_day'
    | 'dream_hour'
    | 'model_connection_id'
    | 'model_id'
  >
>;
export type BotMcpAvailableTool = { server_id: string; server_name: string; tool_name: string; metadata_hash: string };
export type BotMcpToolGrant = {
  id: string; bot_id: string; server_id: string; tool_name: string; metadata_hash: string;
  granted_at_ms: number; revoked_at_ms: number | null;
};
export type BotMcpApproval = {
  id: string; bot_id: string; server_id: string; tool_name: string; metadata_hash: string;
  arguments: Record<string, unknown>; arguments_hash: string; requesting_run_id: string;
  status: string; created_at_ms: number; expires_at_ms: number;
};
export type BotMcpAudit = {
  id: number; bot_id: string; capability: string; server_id: string | null; tool_name: string;
  arguments_hash: string | null; run_id: string | null; approval_id: string | null;
  decision: 'allowed' | 'denied' | 'expired' | 'revoked'; reason: string; created_at_ms: number;
};
export type BotMcpCapabilities = {
  capabilities_paused: boolean; global_mcp_enabled: boolean; actions_today: number;
  actions_per_local_day: number; available_tools: BotMcpAvailableTool[];
  grants: BotMcpToolGrant[]; pending_approvals: BotMcpApproval[]; audit: BotMcpAudit[];
};
export type BotMcpExecution = {
  status: 'executed'; server_id: string; tool_name: string; requesting_run_id: string;
  content_text: string; structured: unknown; truncated: boolean; is_error: boolean;
};

export type BotUsageDay = {
  day: string;
  input_tokens: number;
  output_tokens: number;
  cached_tokens: number;
  model_calls: number;
  /** Bots M007: calls this day whose provider reported no usage. */
  unmetered_calls: number;
};
export type ResearchAudit = { claims_checked: number; claims_flagged: number; unknown_citations: number; uncited_paragraphs: number; numeric_mismatches: number; passed: boolean; issues?: string[] };
export type ResearchPaperExport = { format: string; attachment_id: string; name: string; media_type?: string; bytes: number };
export type ResearchPaper = { attachment_id: string; name: string; media_type?: string; bytes: number; title: string; cited_sources: number; source_count: number; verification?: 'verified' | 'draft'; audit?: ResearchAudit | null; exports?: ResearchPaperExport[] };
export type BundleClaim = { text: string; source_ids: string[]; confidence: string; conflicts?: string[] };
export type BundleSource = { id: string; title: string; url: string; role: string; authority: string; confidence: string; relevance?: string; excerpt?: string };
export type BundleCoverage = { aspect: string; status: 'covered' | 'partial' | 'missing' | string; note?: string };
export type ResearchBundlePart = {
  type: 'research_bundle';
  bundle_id: string;
  question: string;
  aspect?: string | null;
  tier: 'standard' | 'thorough' | string;
  summary: string;
  claims: BundleClaim[];
  sources: BundleSource[];
  coverage: BundleCoverage[];
  gaps: string[];
  source_count: number;
  elapsed_ms: number;
};
/** M011 forward compatibility: per-aspect work-trace grouping. */
export type WorkEvent = { phase: string; label: string; at_ms: number; aspect_id?: string | null };
export type WorkTrace = { duration_ms: number; reasoning: string; reasoning_truncated?: boolean; events: WorkEvent[]; events_truncated?: boolean };
export type MemoryScope = 'global' | 'project';
export type MemoryKind = 'profile' | 'preference' | 'fact' | 'relationship' | 'goal' | 'decision' | 'constraint' | 'other';
export type MemorySensitivity = 'normal' | 'sensitive';
export type MemoryOrigin = 'manual' | 'explicit' | 'import' | 'inferred';
export type MemoryStatus = 'active' | 'superseded';
export type MemorySupersededReason = 'contradicted' | 'duplicate';
export type MemoryEvidenceRole = 'owner' | 'assistant' | 'mixed' | 'unknown';
export type MemoryJobState = 'queued' | 'running' | 'failed' | 'done' | 'cancelled';
export type MemoryJobCounts = Partial<Record<MemoryJobState, number>>;
export type MemoryMaintenanceCounts = {
  scope: MemoryScope;
  folder_id: string | null;
  queued: number;
  running: number;
  done: number;
  failed: number;
  last_completed_at_ms: number | null;
};
export type MemoryStatusOverview = {
  memory_enabled: boolean;
  auto_capture: boolean;
  sensitive_auto_capture: boolean;
  global_items: number;
  project_items: number;
  jobs: MemoryJobCounts;
  maintenance: MemoryMaintenanceCounts[];
};
export type MemoryItem = {
  id: string;
  scope: MemoryScope;
  folder_id: string | null;
  kind: MemoryKind;
  title: string;
  content: string;
  retrieval_keys: string;
  confidence: number;
  importance: number;
  sensitivity: MemorySensitivity;
  pinned: boolean;
  origin: MemoryOrigin;
  status: MemoryStatus;
  valid_from_ms: number;
  valid_to_ms: number | null;
  superseded_by: string | null;
  source_conversation_id: string | null;
  source_message_id: string | null;
  source_run_id: string | null;
  source_label: string | null;
  source_excerpt: string | null;
  evidence_role: MemoryEvidenceRole;
  entities: string[];
  created_at_ms: number;
  updated_at_ms: number;
  last_used_at_ms: number | null;
  use_count: number;
  user_edited: boolean;
};
/** Manager response: the item plus its internal archive reason. */
export type MemoryListEntry = MemoryItem & {
  superseded_reason?: MemorySupersededReason | null;
};
export type MemorySummaryRecord = {
  summary: string;
  updated_at_ms: number;
  previous_summary: string | null;
  previous_updated_at_ms: number | null;
  rejected_updates: number;
  through_message_id?: string | null;
  version?: number;
  source_version?: number;
  conversation_id?: string;
  branch_id?: string;
  folder_id?: string;
};
export type MemorySummariesOverview = {
  scope: MemoryScope;
  folder_id: string | null;
  project_summary: MemorySummaryRecord | null;
  conversation_summaries: MemorySummaryRecord[];
};
export type MemoryConsolidateResult = {
  job_id: string;
  state: MemoryJobState;
  scope: MemoryScope;
  folder_id: string | null;
};
export type MemorySourceKind = MemoryKind | 'summary';
export type MemorySourceScope = MemoryScope | 'conversation';
export type MemorySourceRef =
  | { id: string; title: string; kind: MemoryKind; scope: MemoryScope }
  | { id: string; title: string; kind: 'summary'; scope: 'conversation' | 'project' };
export type MemoryInput = {
  scope: MemoryScope;
  folder_id?: string | null;
  kind: MemoryKind;
  title: string;
  content: string;
  retrieval_keys?: string;
  confidence?: number;
  importance?: number;
  sensitivity?: MemorySensitivity;
  pinned?: boolean;
  origin?: MemoryOrigin;
  entities?: string[];
  source_conversation_id?: string | null;
  source_message_id?: string | null;
  source_run_id?: string | null;
  source_label?: string | null;
  source_excerpt?: string | null;
};
export type MemoryPatch = {
  kind?: MemoryKind;
  title?: string;
  content?: string;
  retrieval_keys?: string;
  confidence?: number;
  importance?: number;
  sensitivity?: MemorySensitivity;
  pinned?: boolean;
  entities?: string[];
};
export type MemoryListQuery = {
  q?: string;
  scope?: MemoryScope;
  folder_id?: string;
  status?: MemoryStatus;
  pinned?: boolean;
  limit?: number;
  offset?: number;
};
export type MemoryClearResult = { cleared: number };
export type MemoryRebuildResult = { rebuilt: boolean };
export type PortableBundle = { format_version: number; sha256: string; data: Record<string, unknown> };
export type Run = { id: string; conversation_id: string; branch_id: string; parent_message_id: string | null; model_connection_id: string; model_id: string; status: 'queued' | 'streaming' | 'completed' | 'cancelled' | 'failed' | 'interrupted'; last_sequence: number; partial_text: string; partial_reasoning: string; instructions_snapshot?: string | null; project_instructions_snapshot?: string | null; thinking_level?: string | null; created_at_ms: number; updated_at_ms: number };
export type GenerationEvent = { version: number; run_id: string; sequence: number; event: { type: 'text_delta'; text: string } | { type: 'reasoning_delta'; text: string } | { type: 'usage'; input_tokens: number | null; output_tokens: number | null } | { type: 'tool_calls_ready'; calls: { id: string; name: string; arguments: string }[] } | { type: 'tool_activity'; phase: string; label: string; evidence_id?: string | null; aspect_id?: string | null } | { type: 'question_ready'; question_id: string; conversation_id: string; questions: PendingQuestion[] } | { type: 'attachment_grounding'; items: { alias: string; attachment_id: string; name: string; page_start?: number; page_end?: number }[] } | { type: 'widget_ready'; widget_id: string; plugin_id: string; resource_uri: string; tool_call_id: string; tool_name: string; input: Record<string, unknown>; content_text: string; structured_content: unknown; meta: Record<string, unknown>; ui_meta: { prefers_border?: boolean; domain?: string; csp?: unknown } } | { type: 'completed'; finish_reason: string | null; final_text?: string; research_paper?: ResearchPaper; gaps?: string[] } | { type: 'cancelled' } | { type: 'failed'; code: string; message: string } | { type: 'interrupted' } };

export class ApiRequestError extends Error {
  readonly status: number;
  readonly code: string;
  /** Retry hint in milliseconds for a typed retryable error (for example a busy sandbox). */
  readonly retryAfterMs?: number;

  constructor(status: number, code: string, message: string, retryAfterMs?: number) {
    super(message);
    this.name = 'ApiRequestError';
    this.status = status;
    this.code = code;
    this.retryAfterMs = retryAfterMs;
  }
}


export async function health(): Promise<Health> {
  const response = await fetch('/api/v1/healthz', { headers: { Accept: 'application/json' } });
  if (!response.ok) throw new Error(`Server health request failed (${response.status})`);
  return response.json() as Promise<Health>;
}

export async function connections(): Promise<Connection[]> {
  return request('/api/v1/connections');
}

export async function saveConnection(input: ConnectionInput, id?: string): Promise<Connection> {
  return request(id ? `/api/v1/connections/${encodeURIComponent(id)}` : '/api/v1/connections', {
    method: id ? 'PUT' : 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(input)
  });
}

export async function deleteConnection(id: string): Promise<void> {
  await request(`/api/v1/connections/${encodeURIComponent(id)}`, { method: 'DELETE' });
}

export async function checkConnection(id: string): Promise<{ connected: boolean; model_count: number }> {
  return request(`/api/v1/connections/${encodeURIComponent(id)}/test`, {
    method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{}'
  });
}

export async function models(id: string): Promise<Model[]> {
  return request(`/api/v1/connections/${encodeURIComponent(id)}/models`);
}

export async function conversations(includeArchived = false): Promise<Conversation[]> { return request(`/api/v1/conversations?include_archived=${includeArchived}&limit=${RECENT_LOAD_LIMIT}`); }
export async function conversationsInFolder(folderId: string, limit: number, offset: number): Promise<Conversation[]> { return request(`/api/v1/conversations?folder_id=${encodeURIComponent(folderId)}&limit=${limit}&offset=${offset}`); }
export async function searchMessages(q: string, offset = 0, includeArchived = false): Promise<SearchResult[]> { return request(`/api/v1/search?q=${encodeURIComponent(q)}&limit=20&offset=${offset}&include_archived=${includeArchived}`); }
export async function rebuildSearchIndex(): Promise<void> { await request('/api/v1/search/rebuild', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{}' }); }
export async function folders(): Promise<Folder[]> { return request('/api/v1/folders'); }
export async function createFolder(name: string): Promise<Folder> { return request('/api/v1/folders', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ name }) }); }
export async function updateFolder(id: string, input: FolderPatch): Promise<Folder> {
  return request(`/api/v1/folders/${encodeURIComponent(id)}`, { method: 'PATCH', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(input) });
}
export async function deleteFolder(id: string): Promise<void> {
  await request(`/api/v1/folders/${encodeURIComponent(id)}`, { method: 'DELETE' });
}
export async function updateOrganization(id: string, body: { pinned?: boolean; archived?: boolean }): Promise<void> { await request(`/api/v1/conversations/${encodeURIComponent(id)}/organization`, { method: 'PUT', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) }); }
export async function assignFolder(id: string, folder_id: string): Promise<void> { await request(`/api/v1/conversations/${encodeURIComponent(id)}/folder`, { method: 'PUT', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ folder_id }) }); }
export async function unfileConversation(id: string): Promise<void> { await request(`/api/v1/conversations/${encodeURIComponent(id)}/folder`, { method: 'DELETE' }); }
export async function getDraft(id: string): Promise<Draft | null> { return request(`/api/v1/conversations/${encodeURIComponent(id)}/draft`); }
export async function saveDraft(id: string, content: string): Promise<void> { await request(`/api/v1/conversations/${encodeURIComponent(id)}/draft`, { method: 'PUT', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ content }) }); }
export async function clearDraft(id: string): Promise<void> { await request(`/api/v1/conversations/${encodeURIComponent(id)}/draft`, { method: 'DELETE' }); }
export async function exportBundle(): Promise<PortableBundle> { return request('/api/v1/export'); }
export type ImportPreviewCounts = {
  conversations: number; branches: number; messages: number; runs: number; existing_id_conflicts: number;
  bots?: number; agents?: number; leads?: number; subagents?: number; agent_messages?: number;
  agent_notes?: number; blackboard_entries?: number; task_groups?: number; task_items?: number;
  unowned_agents?: number; archived_ephemeral?: number;
};
export async function importBundle(bundle: PortableBundle, mode: 'merge' | 'replace', dry_run: boolean): Promise<{ preview: ImportPreviewCounts; imported: boolean }> {
  return request('/api/v1/import', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ bundle, mode, dry_run }) });
}
/** A008: the human-readable archive of one group. Markdown is for reading and JSON is
 * for machines; neither is an import source — only the full export bundle is. */
export async function taskGroupArchive(id: string, format: 'md' | 'json' = 'md'): Promise<string> {
  return request(`/api/v1/task-groups/${encodeURIComponent(id)}/export?format=${encodeURIComponent(format)}`);
}
export async function createConversation(folderId?: string, mcpConsent = true): Promise<Conversation> {
  return request('/api/v1/conversations', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ ...(folderId ? { folder_id: folderId } : {}), mcp_consent: mcpConsent })
  });
}
export async function conversation(id: string): Promise<ConversationDetail> { return request(`/api/v1/conversations/${encodeURIComponent(id)}`); }
export async function conversationWidgetSnapshots(id: string): Promise<WidgetSnapshot[]> {
  return request(`/api/v1/conversations/${encodeURIComponent(id)}/widget-snapshots`);
}
export async function writeWidgetSnapshot(messageId: string, body: WidgetSnapshotInput): Promise<void> {
  await request(`/api/v1/messages/${encodeURIComponent(messageId)}/widget-snapshots`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body)
  });
}
export async function plugins(): Promise<PluginSummary[]> { return request('/api/v1/plugins'); }
export async function addPlugin(input: PluginAddInput): Promise<PluginSummary> {
  return request('/api/v1/plugins', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(input) });
}
export async function patchPlugin(id: string, input: PluginPatchInput): Promise<PluginSummary> {
  return request(`/api/v1/plugins/${encodeURIComponent(id)}`, { method: 'PATCH', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(input) });
}
export async function deletePlugin(id: string): Promise<void> {
  await request(`/api/v1/plugins/${encodeURIComponent(id)}`, { method: 'DELETE' });
}
export async function testPlugin(id: string): Promise<PluginSummary> {
  return request(`/api/v1/plugins/${encodeURIComponent(id)}/test`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{}' });
}
export async function pluginTools(id: string): Promise<PluginTools> {
  return request(`/api/v1/plugins/${encodeURIComponent(id)}/tools`);
}
/** Fetch one plugin UI resource as an HTML string; the server sends `text/plain`. */
export async function pluginUiResource(id: string, resourceId: string, signal?: AbortSignal): Promise<string> {
  const response = await fetch(`/api/v1/plugins/${encodeURIComponent(id)}/ui/${encodeURIComponent(resourceId)}`, {
    signal,
    headers: { Accept: 'text/plain' }
  });
  if (!response.ok) throw await apiErrorFromResponse(response, `Plugin resource request failed (${response.status}).`);
  const text = await response.text();
  if (text.length > 512 * 1024) throw new ApiRequestError(response.status, 'resource_too_large', 'The plugin widget resource is too large to render.');
  return text;
}
export async function callPluginTool(id: string, body: { tool: string; arguments: Record<string, unknown>; source: 'widget'; run_id?: string }): Promise<PluginCallResult> {
  return request(`/api/v1/plugins/${encodeURIComponent(id)}/call`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
}
export async function createPluginUiSession(id: string, resourceUri: string): Promise<PluginUiSession> {
  return request(`/api/v1/plugins/${encodeURIComponent(id)}/ui-session`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ resource_uri: resourceUri })
  });
}

/** Release one sandbox session as soon as its iframe is removed. */
export async function releasePluginUiSession(id: string, token: string): Promise<void> {
  await request(`/api/v1/plugins/${encodeURIComponent(id)}/ui-session/${encodeURIComponent(token)}`, {
    method: 'DELETE'
  });
}
export async function selectBranch(conversationId: string, branchId: string): Promise<void> { await request(`/api/v1/conversations/${encodeURIComponent(conversationId)}/branches/${encodeURIComponent(branchId)}/select`, { method: 'POST' }); }
export async function editMessage(conversationId: string, messageId: string, content: string, tool?: 'deepresearch'): Promise<Branch> { return request(`/api/v1/conversations/${encodeURIComponent(conversationId)}/messages/${encodeURIComponent(messageId)}/edit`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ content, tool }) }); }
export async function generateFromMessage(messageId: string, model_connection_id: string, model_id: string, thinking_level?: string | null): Promise<Run> { return request(`/api/v1/messages/${encodeURIComponent(messageId)}/generate`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ model_connection_id, model_id, thinking_level: thinking_level ?? null }) }); }
export async function branchMessage(messageId: string): Promise<Conversation> { return request(`/api/v1/messages/${encodeURIComponent(messageId)}/branch`, { method: 'POST' }); }
export async function regenerateMessage(messageId: string, model_connection_id: string, model_id: string, thinking_level?: string | null): Promise<Run> { return request(`/api/v1/messages/${encodeURIComponent(messageId)}/regenerate`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ model_connection_id, model_id, thinking_level: thinking_level ?? null }) }); }
export type PatchConversation = { title?: string; instructions?: string; model_web_search?: boolean; model_ui?: boolean; model_plugins?: boolean; memory_enabled?: boolean };
export async function patchConversation(id: string, body: PatchConversation): Promise<Conversation | undefined> {
  return request(`/api/v1/conversations/${encodeURIComponent(id)}`, { method: 'PATCH', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
}
export async function renameConversation(id: string, title: string): Promise<void> { await patchConversation(id, { title }); }
export async function deleteConversation(id: string, deleteDerivedMemories = false): Promise<void> {
  const query = `?delete_derived_memories=${deleteDerivedMemories ? 'true' : 'false'}`;
  return request(`/api/v1/conversations/${encodeURIComponent(id)}${query}`, { method: 'DELETE' });
}
/** Questions M001: one structured question the agent asked. */
export type QuestionOption = { id: string; label: string };
export type PendingQuestion = {
  id: string;
  prompt: string;
  options: QuestionOption[];
  allow_freeform: boolean;
  allow_skip: boolean;
};
/** The owner's answer to one question. */
export type QuestionAnswer = {
  question_id: string;
  option_id?: string | null;
  text?: string | null;
  skipped: boolean;
};
/** One pending question set a run is waiting on. */
export type QuestionSet = {
  id: string;
  run_id: string;
  conversation_id: string;
  questions: PendingQuestion[];
  created_at_ms: number;
};

/** Pets M001: the newest thing the assistant said in a conversation. */
export type LatestMessage = {
  id: string;
  role: string;
  text: string;
  created_at_ms: number;
};

/**
 * The newest assistant message of a conversation.
 *
 * A pet follows one bot and asks for this instead of the transcript: a bot
 * chat can run for months, and the pet needs one line, not the whole history.
 */
export async function latestConversationMessage(conversationId: string): Promise<LatestMessage | null> {
  const response = await request<{ message: LatestMessage | null }>(
    `/api/v1/conversations/${encodeURIComponent(conversationId)}/latest-message`
  );
  return response.message ?? null;
}

/** Pets M001: one turn of a conversation, for the pet's chat window. */
export type ConversationMessage = {
  id: string;
  role: string;
  text: string;
  created_at_ms: number;
};

/**
 * The newest turns of a conversation.
 *
 * A pet shows a window of the bot's chat, not the whole transcript: the
 * window asks for the last few turns and the server answers with them, so
 * a bot chat that has run for months still opens in a moment.
 */
export async function conversationMessages(conversationId: string, limit = 50): Promise<ConversationMessage[]> {
  const response = await request<{ messages: ConversationMessage[] }>(
    `/api/v1/conversations/${encodeURIComponent(conversationId)}/messages?limit=${limit}`
  );
  return response.messages ?? [];
}

/** Questions M001: the pending questions of one conversation. */
export async function conversationQuestions(conversationId: string): Promise<QuestionSet[]> {
  const response = await request<{ questions: QuestionSet[] }>(
    `/api/v1/conversations/${encodeURIComponent(conversationId)}/questions`
  );
  return response.questions ?? [];
}

/** Questions M001: read one pending question set. */
export async function question(questionId: string): Promise<QuestionSet> {
  return request(`/api/v1/questions/${encodeURIComponent(questionId)}`);
}

/** Questions M001: answer a pending question set and wake the run. */
export async function answerQuestion(questionId: string, answers: QuestionAnswer[]): Promise<void> {
  await request(`/api/v1/questions/${encodeURIComponent(questionId)}/answer`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ answers })
  });
}

export async function latestRun(id: string): Promise<Run | null> { return request(`/api/v1/conversations/${encodeURIComponent(id)}/latest-run`); }

// Scheduled tasks M001. All mutations stay JSON; no new raw-body route exists.
export async function scheduledTasks(conversationId?: string): Promise<ScheduledTask[]> {
  const suffix = conversationId ? `?conversation_id=${encodeURIComponent(conversationId)}` : '';
  return request(`/api/v1/scheduled-tasks${suffix}`);
}
export async function scheduledTask(id: string): Promise<ScheduledTask> {
  return request(`/api/v1/scheduled-tasks/${encodeURIComponent(id)}`);
}
export async function createScheduledTask(input: ScheduledTaskInput): Promise<ScheduledTask> {
  return request('/api/v1/scheduled-tasks', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(input) });
}
export async function patchScheduledTask(id: string, input: ScheduledTaskPatch): Promise<ScheduledTask> {
  return request(`/api/v1/scheduled-tasks/${encodeURIComponent(id)}`, { method: 'PATCH', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(input) });
}
export async function deleteScheduledTask(id: string): Promise<void> {
  await request(`/api/v1/scheduled-tasks/${encodeURIComponent(id)}`, { method: 'DELETE' });
}
export async function runScheduledTaskNow(id: string): Promise<ScheduledTaskRun> {
  return request(`/api/v1/scheduled-tasks/${encodeURIComponent(id)}/run-now`, { method: 'POST' });
}
export async function cancelScheduledTaskRun(id: string): Promise<void> {
  await request(`/api/v1/scheduled-tasks/${encodeURIComponent(id)}/cancel-run`, { method: 'POST' });
}
export async function scheduledTaskRuns(id: string): Promise<ScheduledTaskRun[]> {
  return request(`/api/v1/scheduled-tasks/${encodeURIComponent(id)}/runs`);
}
export async function notifications(limit = 20): Promise<NotificationRecord[]> {
  return request(`/api/v1/notifications?limit=${limit}&offset=0`);
}
export async function unreadNotificationCount(): Promise<number> {
  const payload = await request<{ unread: number }>('/api/v1/notifications/unread-count');
  return typeof payload.unread === 'number' ? payload.unread : 0;
}
export async function markNotificationRead(id: string): Promise<void> {
  await request(`/api/v1/notifications/${encodeURIComponent(id)}/read`, { method: 'POST' });
}
export async function markAllNotificationsRead(): Promise<void> {
  await request('/api/v1/notifications/read-all', { method: 'POST' });
}
export async function deleteNotification(id: string): Promise<void> {
  await request(`/api/v1/notifications/${encodeURIComponent(id)}`, { method: 'DELETE' });
}
export async function agentMessages(id: string, viewerAgentId: string): Promise<AgentMessageRecord[]> {
  const response = await request<AgentMessageRecord[] | { messages?: AgentMessageRecord[] }>(
    '/api/v1/agents/' + encodeURIComponent(id) + '/messages?viewer_agent_id=' + encodeURIComponent(viewerAgentId)
  );
  return Array.isArray(response) ? response : response.messages ?? [];
}
/** The owner answers a root agent's question from the console queue. */
export async function answerAgentQuestion(rootAgentId: string, messageId: string, answer: string): Promise<AgentMessageRecord> {
  return request('/api/v1/agents/' + encodeURIComponent(rootAgentId) + '/questions/' + encodeURIComponent(messageId) + '/answer', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ answer }) });
}
export async function agentGrants(id: string): Promise<AgentGrantRecord[]> {
  const response = await request<AgentGrantRecord[] | { grants?: AgentGrantRecord[] }>('/api/v1/agents/' + encodeURIComponent(id) + '/grants');
  return Array.isArray(response) ? response : response.grants ?? [];
}
export async function createAgentGrant(input: { agent_id: string; capability: string; scope?: Record<string, unknown>; expires_at_ms?: number }): Promise<AgentGrantRecord> {
  const { agent_id, ...body } = input;
  return request('/api/v1/agents/' + encodeURIComponent(agent_id) + '/grants', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
}
export async function revokeAgentGrant(agentId: string, grantId: string): Promise<{ revoked: boolean; revoked_at_ms: number }> {
  return request('/api/v1/agents/' + encodeURIComponent(agentId) + '/grants/' + encodeURIComponent(grantId), { method: 'DELETE' });
}
/** The owner resolves an agent's capability request from the queue: grant or deny. */
export async function resolveCapabilityRequest(rootAgentId: string, messageId: string, decision: 'grant' | 'deny'): Promise<{ resolved: boolean; decision: string }> {
  return request('/api/v1/agents/' + encodeURIComponent(rootAgentId) + '/capability-requests/' + encodeURIComponent(messageId), { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ decision }) });
}
export async function agentAudit(id: string): Promise<AgentAuditEntry[]> {
  const response = await request<AgentAuditEntry[] | { entries?: AgentAuditEntry[] }>('/api/v1/agents/' + encodeURIComponent(id) + '/audit');
  return Array.isArray(response) ? response : response.entries ?? [];
}
export async function memoryQuarantine(): Promise<MemoryQuarantineItem[]> {
  const response = await request<MemoryQuarantineItem[] | { items?: MemoryQuarantineItem[] }>('/api/v1/agent-memories/quarantined');
  return Array.isArray(response) ? response : response.items ?? [];
}
export async function promoteMemoryQuarantine(id: string, expectedUpdatedAtMs: number): Promise<{ promoted: boolean }> {
  return request('/api/v1/agent-memories/quarantined/' + encodeURIComponent(id) + '/promote', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ expected_updated_at_ms: expectedUpdatedAtMs }) });
}
export async function rejectMemoryQuarantine(id: string, reason: string): Promise<{ rejected: boolean }> {
  return request('/api/v1/agent-memories/quarantined/' + encodeURIComponent(id) + '/reject', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ reason }) });
}
export async function editMemoryQuarantine(id: string, input: { title: string; content: string }): Promise<{ id: string; title: string; content: string; updated_at_ms: number }> {
  return request('/api/v1/agent-memories/quarantined/' + encodeURIComponent(id), { method: 'PATCH', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(input) });
}

export async function agentTree(root?: string): Promise<AgentTreeNode[]> {
  return request('/api/v1/agents' + (root ? '?root=' + encodeURIComponent(root) : ''));
}
export async function listAgentTeams(): Promise<{ teams: AgentTeam[] }> {
  return request('/api/v1/agents/teams');
}
export async function getAgentActivity(id: string, limit = 50): Promise<{ agent_id: string; entries: AgentActivityEntry[] }> {
  return request('/api/v1/agents/' + encodeURIComponent(id) + '/activity?limit=' + encodeURIComponent(String(limit)));
}
export async function getAgent(id: string): Promise<AgentDetail> { return request('/api/v1/agents/' + encodeURIComponent(id)); }
export async function getAgentMemory(id: string, viewerAgentId: string): Promise<AgentMemoryBundle> {
  return request('/api/v1/agents/' + encodeURIComponent(id) + '/memory?viewer_agent_id=' + encodeURIComponent(viewerAgentId));
}
export async function createAgent(input: NewAgent): Promise<AgentRecord> {
  return request('/api/v1/agents', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(input) });
}
export async function patchAgent(id: string, patch: AgentPatch): Promise<AgentRecord> {
  return request('/api/v1/agents/' + encodeURIComponent(id), { method: 'PATCH', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(patch) });
}
export async function pauseAgent(id: string): Promise<AgentRecord> { return request('/api/v1/agents/' + encodeURIComponent(id) + '/pause', { method: 'POST' }); }
export async function resumeAgent(id: string): Promise<AgentRecord> { return request('/api/v1/agents/' + encodeURIComponent(id) + '/resume', { method: 'POST' }); }
export async function archiveAgent(id: string): Promise<AgentRecord> { return request('/api/v1/agents/' + encodeURIComponent(id) + '/archive', { method: 'POST' }); }
export async function ownerQueue(rootAgentId: string): Promise<OwnerQueueItem[]> {
  return request('/api/v1/owner-queue?root_agent_id=' + encodeURIComponent(rootAgentId));
}
export async function manageAgentLifecycle(id: string, input: OwnerLifecycleRequest): Promise<AgentLifecycleResult> {
  return request('/api/v1/agents/' + encodeURIComponent(id) + '/lifecycle', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(input) });
}
export async function requestAgentCut(leadId: string, input: CutRequest): Promise<AgentMessageRecord> {
  return request('/api/v1/agents/' + encodeURIComponent(leadId) + '/cut-request', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(input) });
}
export async function replyAgentCutPlan(leadId: string, input: CutPlanRequest): Promise<AgentMessageRecord> {
  return request('/api/v1/agents/' + encodeURIComponent(leadId) + '/cut-plan', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(input) });
}
export async function decideAgentCut(leadId: string, input: CutDecisionRequest): Promise<AgentMessageRecord> {
  return request('/api/v1/agents/' + encodeURIComponent(leadId) + '/cut-decision', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(input) });
}
export async function agentNotes(subjectAgentId: string, viewerAgentId: string): Promise<AgentNoteRecord[]> {
  return request('/api/v1/agents/' + encodeURIComponent(subjectAgentId) + '/notes?viewer_agent_id=' + encodeURIComponent(viewerAgentId));
}
export async function createAgentNote(subjectAgentId: string, input: CreateAgentNote): Promise<AgentNoteRecord> {
  return request('/api/v1/agents/' + encodeURIComponent(subjectAgentId) + '/notes', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(input) });
}
export async function updateAgentNote(id: string, input: UpdateAgentNote): Promise<AgentNoteRecord> {
  return request('/api/v1/agent-notes/' + encodeURIComponent(id), { method: 'PATCH', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(input) });
}
export async function deleteAgentNote(id: string, viewerAgentId: string): Promise<void> {
  await request('/api/v1/agent-notes/' + encodeURIComponent(id) + '?viewer_agent_id=' + encodeURIComponent(viewerAgentId), { method: 'DELETE' });
}
export async function blackboardEntries(groupId: string, viewerAgentId: string): Promise<BlackboardEntryRecord[]> {
  return request('/api/v1/task-groups/' + encodeURIComponent(groupId) + '/blackboard?viewer_agent_id=' + encodeURIComponent(viewerAgentId));
}
export async function createBlackboardEntry(groupId: string, input: CreateBlackboardEntry): Promise<BlackboardEntryRecord> {
  return request('/api/v1/task-groups/' + encodeURIComponent(groupId) + '/blackboard', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(input) });
}
export async function updateBlackboardEntry(id: string, input: UpdateBlackboardEntry): Promise<BlackboardEntryRecord> {
  return request('/api/v1/blackboard-entries/' + encodeURIComponent(id), { method: 'PATCH', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(input) });
}
export async function deleteBlackboardEntry(id: string, viewerAgentId: string): Promise<void> {
  await request('/api/v1/blackboard-entries/' + encodeURIComponent(id) + '?viewer_agent_id=' + encodeURIComponent(viewerAgentId), { method: 'DELETE' });
}
export async function waiveTaskItem(id: string, notes = ''): Promise<TaskItemRecord> {
  return request('/api/v1/task-items/' + encodeURIComponent(id) + '/waive', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ notes }) });
}
export async function taskGroups(leadAgentId?: string, state?: TaskGroupState): Promise<TaskGroupRecord[]> {
  const params = new URLSearchParams();
  if (leadAgentId) params.set('lead_agent_id', leadAgentId);
  if (state) params.set('state', state);
  const query = params.toString();
  return request('/api/v1/task-groups' + (query ? '?' + query : ''));
}
export async function createTaskGroup(input: NewTaskGroup): Promise<TaskGroupRecord> {
  return request('/api/v1/task-groups', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(input) });
}
export async function getTaskGroup(id: string): Promise<TaskGroupDetail> { return request('/api/v1/task-groups/' + encodeURIComponent(id)); }
export async function patchTaskGroup(id: string, patch: TaskGroupPatch): Promise<TaskGroupRecord> {
  return request('/api/v1/task-groups/' + encodeURIComponent(id), { method: 'PATCH', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(patch) });
}
export async function transitionTaskGroup(id: string, action: 'pause' | 'resume' | 'cancel'): Promise<TaskGroupRecord> {
  return request('/api/v1/task-groups/' + encodeURIComponent(id) + '/' + action, { method: 'POST' });
}
export async function createTaskItem(groupId: string, input: NewTaskItem): Promise<TaskItemRecord> {
  return request('/api/v1/task-groups/' + encodeURIComponent(groupId) + '/items', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(input) });
}
export async function patchTaskItem(id: string, patch: TaskItemPatch): Promise<TaskItemRecord> {
  return request('/api/v1/task-items/' + encodeURIComponent(id), { method: 'PATCH', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(patch) });
}
export async function taskEvents(groupId: string, after?: number): Promise<AgentTaskEvent[]> {
  const query = after === undefined ? '' : '?after=' + encodeURIComponent(String(after));
  return request('/api/v1/task-groups/' + encodeURIComponent(groupId) + '/events' + query);
}

export async function bots(): Promise<BotRecord[]> {
  return request('/api/v1/bots');
}
export async function createBot(name?: string): Promise<BotRecord> {
  const clean = name?.trim();
  return request('/api/v1/bots', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(clean ? { name: clean } : {})
  });
}
export async function patchBot(id: string, patch: BotPatch): Promise<BotRecord> {
  return request(`/api/v1/bots/${encodeURIComponent(id)}`, {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(patch)
  });
}
export async function getBotCapabilities(id: string): Promise<BotCapabilitySummary> {
  return request('/api/v1/bots/' + encodeURIComponent(id) + '/capabilities');
}
export async function denyBotCapability(id: string, capability: string): Promise<{ denied: BotCapabilitySummary['denied'] }> {
  return request('/api/v1/bots/' + encodeURIComponent(id) + '/capabilities/deny', {
    method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ capability })
  });
}
export async function allowBotCapability(id: string, capability: string): Promise<{ denied: BotCapabilitySummary['denied'] }> {
  return request('/api/v1/bots/' + encodeURIComponent(id) + '/capabilities/allow', {
    method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ capability })
  });
}
export async function setBotAutonomy(id: string, autonomous: boolean): Promise<{ autonomous: boolean }> {
  return request('/api/v1/bots/' + encodeURIComponent(id) + '/autonomy', {
    method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ autonomous })
  });
}
/** Bots M002: the extra lasts until the next local midnight, computed by the server. */
export async function tempIncreaseBot(id: string, extra: number): Promise<BotRecord> {
  return request(`/api/v1/bots/${encodeURIComponent(id)}/temp-increase`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ extra })
  });
}
/** Bots M002: per-day usage history, newest first. */
export async function botUsage(id: string, days?: number): Promise<BotUsageDay[]> {
  const query = days === undefined ? '' : `?days=${encodeURIComponent(String(days))}`;
  return request(`/api/v1/bots/${encodeURIComponent(id)}/usage${query}`);
}
export async function stopBot(id: string): Promise<BotRecord> {
  return request(`/api/v1/bots/${encodeURIComponent(id)}/stop`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{}' });
}
export async function pauseBot(id: string): Promise<BotRecord> {
  return request(`/api/v1/bots/${encodeURIComponent(id)}/pause`, { method: 'POST' });
}
/**
 * Bots M003: request a manual wake. The server may coalesce it into the one
 * open wake and returns the merged record with 202.
 */
export async function wakeBot(id: string, reason?: string): Promise<BotWakeRecord> {
  const clean = reason?.trim();
  return request(`/api/v1/bots/${encodeURIComponent(id)}/wake`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(clean ? { reason: clean } : {})
  });
}
/** Bots M003: recent wake history, newest first. The server default is 20, max 100. */
export async function botWakes(id: string, limit?: number): Promise<BotWakeRecord[]> {
  const query = limit === undefined ? '' : `?limit=${encodeURIComponent(String(limit))}`;
  return request(`/api/v1/bots/${encodeURIComponent(id)}/wakes${query}`);
}
/** Bots M011: the checks the bot owns, in the server's order. */
export async function botChecks(id: string): Promise<BotCheck[]> {
  return request(`/api/v1/bots/${encodeURIComponent(id)}/checks`);
}
/** Bots M011: update a check. The owner manages it; only the bot writes the script. */
export async function patchBotCheck(
  id: string,
  checkId: string,
  patch: BotCheckPatch
): Promise<BotCheck> {
  return request(
    `/api/v1/bots/${encodeURIComponent(id)}/checks/${encodeURIComponent(checkId)}`,
    {
      method: 'PATCH',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(patch)
    }
  );
}
/** Bots M011: delete a check and its runs; the server answers 204. */
export async function deleteBotCheck(id: string, checkId: string): Promise<void> {
  await request(`/api/v1/bots/${encodeURIComponent(id)}/checks/${encodeURIComponent(checkId)}`, {
    method: 'DELETE'
  });
}
/**
 * Bots M011: ask the server to run a check now. It answers 202 and the
 * checklist refresh is the source of truth, so the body is not parsed.
 */
export async function runBotCheck(id: string, checkId: string): Promise<void> {
  await requestAccepted(
    `/api/v1/bots/${encodeURIComponent(id)}/checks/${encodeURIComponent(checkId)}/run`
  );
}
/** Bots M011: recent runs of a check, newest first. The server default is 20. */
export async function botCheckRuns(
  id: string,
  checkId: string,
  limit?: number
): Promise<BotCheckRun[]> {
  const query = limit === undefined ? '' : `?limit=${encodeURIComponent(String(limit))}`;
  return request(
    `/api/v1/bots/${encodeURIComponent(id)}/checks/${encodeURIComponent(checkId)}/runs${query}`
  );
}
/**
 * Bots M004: the continuity note, the dream schedule and the rolling-summary
 * diagnostics. The Settings memory panel fetches it on open, never on a timer.
 */
export async function botContinuity(id: string): Promise<BotContinuity> {
  return request(`/api/v1/bots/${encodeURIComponent(id)}/continuity`);
}
/**
 * Bots M008: the composed context the next owner turn or wake will use. The
 * optional branch selects the installed summary, exactly as a send would.
 * Bots M012 adds the wake profile, which carries the outcomes section and
 * retrieves against the reason the owner supplies.
 */
export async function botContextPreview(
  id: string,
  branchId?: string,
  options: { profile?: 'chat' | 'wake'; reason?: string } = {}
): Promise<BotContextPreview> {
  const clean = branchId?.trim();
  const query: string[] = [];
  if (clean) query.push(`branch_id=${encodeURIComponent(clean)}`);
  if (options.profile === 'wake') {
    query.push('profile=wake');
    if (options.reason) query.push(`reason=${encodeURIComponent(options.reason)}`);
  }
  const suffix = query.length ? `?${query.join('&')}` : '';
  return request(`/api/v1/bots/${encodeURIComponent(id)}/context-preview${suffix}`);
}
/**
 * Bots M013: one memory change a bot proposed for the owner to review. The
 * model never writes memory; only the owner applies or rejects.
 */
export type MemoryProposal = {
  id: string;
  bot_id: string;
  folder_id: string;
  action: 'supersede' | 'merge' | 'promote';
  target_memory_id: string | null;
  title: string;
  content: string;
  kind: string;
  retrieval_keys: string;
  entities: string[];
  importance: number;
  confidence: number;
  evidence_quote: string;
  evidence_message_id: string | null;
  evidence_role: string;
  rationale: string;
  requires_owner: boolean;
  status: 'pending' | 'applied' | 'rejected' | 'expired';
  created_at_ms: number;
  resolved_at_ms: number | null;
  resolution_note: string | null;
  /** Filled by the list route when the target still exists. */
  target_title?: string;
  target_content?: string;
  target_status?: string;
};
export type MemoryProposalList = {
  pending: number;
  proposals: MemoryProposal[];
};

/**
 * Bots M013: the owner's review queue. `expire` runs server-side first, so a
 * proposal whose target vanished arrives as `expired`.
 */
export async function botMemoryProposals(
  id: string,
  status: 'pending' | 'applied' | 'rejected' | 'expired' = 'pending'
): Promise<MemoryProposalList> {
  return request(
    `/api/v1/bots/${encodeURIComponent(id)}/memory-proposals?status=${encodeURIComponent(status)}`
  );
}
/** Bots M013: apply one pending proposal. A protected target needs confirmation. */
export async function applyMemoryProposal(
  id: string,
  proposalId: string,
  confirmProtected = false
): Promise<{ status: string; memory_id: string }> {
  return request(
    `/api/v1/bots/${encodeURIComponent(id)}/memory-proposals/${encodeURIComponent(proposalId)}/apply`,
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ confirm_protected: confirmProtected })
    }
  );
}
/** Bots M013: reject one pending proposal. No memory is touched. */
export async function rejectMemoryProposal(
  id: string,
  proposalId: string,
  note?: string
): Promise<{ status: string }> {
  return request(
    `/api/v1/bots/${encodeURIComponent(id)}/memory-proposals/${encodeURIComponent(proposalId)}/reject`,
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(note ? { note } : {})
    }
  );
}
/**
 * Bots M004: enqueue a dream wake now. The server coalesces the request into
 * the one open wake and returns the merged record with 202.
 */
export async function dreamBot(id: string): Promise<BotWakeRecord> {
  return request(`/api/v1/bots/${encodeURIComponent(id)}/dream`, { method: 'POST' });
}
export async function resumeBot(id: string): Promise<BotRecord> {
  return request(`/api/v1/bots/${encodeURIComponent(id)}/resume`, { method: 'POST' });
}
export async function retireBot(id: string): Promise<BotRecord> {
  return request(`/api/v1/bots/${encodeURIComponent(id)}/retire`, { method: 'POST' });
}
export async function reenlistBot(id: string): Promise<BotRecord> {
  return request(`/api/v1/bots/${encodeURIComponent(id)}/re-enlist`, { method: 'POST' });
}
export async function deleteBot(id: string): Promise<void> {
  await request(`/api/v1/bots/${encodeURIComponent(id)}`, { method: 'DELETE' });
}
/**
 * Subscribe to the workspace change signal. It deliberately carries no rows:
 * a reconnect (or a `changed` event) refetches the durable list API.
 */
export function subscribeToWorkspaceEvents(onChanged: (scope: string) => void): () => void {
  if (typeof EventSource === 'undefined') return () => {};
  const source = new EventSource('/api/v1/notifications/events');
  const handler = (event: MessageEvent<string>) => {
    try {
      const payload = JSON.parse(event.data ?? '{}') as { scope?: string };
      onChanged(typeof payload.scope === 'string' ? payload.scope : 'notifications');
    } catch {
      onChanged('notifications');
    }
  };
  source.addEventListener('changed', handler as EventListener);
  return () => {
    source.removeEventListener('changed', handler as EventListener);
    source.close();
  };
}
export async function memories(query: MemoryListQuery = {}): Promise<MemoryListEntry[]> {
  const params = new URLSearchParams();
  if (query.q?.trim()) params.set('q', query.q.trim());
  if (query.scope) params.set('scope', query.scope);
  if (query.folder_id) params.set('folder_id', query.folder_id);
  if (query.status) params.set('status', query.status);
  if (query.pinned !== undefined) params.set('pinned', query.pinned ? 'true' : 'false');
  if (query.limit !== undefined) params.set('limit', String(query.limit));
  if (query.offset !== undefined) params.set('offset', String(query.offset));
  const suffix = params.toString();
  return request(`/api/v1/memories${suffix ? `?${suffix}` : ''}`);
}
export async function memoryStatus(): Promise<MemoryStatusOverview> {
  return request('/api/v1/memories/status');
}
export async function consolidateMemories(scope: MemoryScope, folderId?: string): Promise<MemoryConsolidateResult> {
  const body = scope === 'project' ? { scope, folder_id: folderId } : { scope };
  return request('/api/v1/memories/consolidate', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
}
export async function memorySummaries(scope: MemoryScope, folderId?: string): Promise<MemorySummariesOverview> {
  const params = new URLSearchParams({ scope });
  if (scope === 'project' && folderId) params.set('folder_id', folderId);
  return request(`/api/v1/memories/summaries?${params.toString()}`);
}
export async function createMemory(input: MemoryInput): Promise<MemoryItem> {
  return request('/api/v1/memories', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(input) });
}
export async function updateMemory(id: string, patch: MemoryPatch): Promise<MemoryItem> {
  return request(`/api/v1/memories/${encodeURIComponent(id)}`, { method: 'PATCH', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(patch) });
}
export async function deleteMemory(id: string): Promise<void> {
  await request(`/api/v1/memories/${encodeURIComponent(id)}`, { method: 'DELETE' });
}
export async function clearMemories(scope: MemoryScope, folderId?: string): Promise<MemoryClearResult> {
  const body = scope === 'project' ? { scope, folder_id: folderId } : { scope };
  return request('/api/v1/memories/clear', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
}
export async function rebuildMemoryIndex(): Promise<MemoryRebuildResult> {
  return request('/api/v1/memories/rebuild', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{}' });
}
export async function uploadAttachment(
  file: File,
  options: { onProgress?: (percent: number) => void; signal?: AbortSignal } = {}
): Promise<Attachment> {
  return new Promise((resolve, reject) => {
    if (options.signal?.aborted) {
      reject(new DOMException('Upload cancelled.', 'AbortError'));
      return;
    }
    const xhr = new XMLHttpRequest();
    xhr.open('POST', '/api/v1/attachments');
    xhr.setRequestHeader('Content-Type', file.type || 'application/octet-stream');
    // XHR header values are ByteStrings; percent-encoding keeps every Unicode
    // filename within that boundary and the server decodes it as UTF-8.
    xhr.setRequestHeader('X-Eggui-Filename', encodeURIComponent(file.name));
    const abort = () => xhr.abort();
    options.signal?.addEventListener('abort', abort, { once: true });
    const cleanup = () => options.signal?.removeEventListener('abort', abort);
    xhr.upload.onprogress = event => { if (event.lengthComputable) options.onProgress?.(Math.round((event.loaded / event.total) * 100)); };
    xhr.onerror = () => { cleanup(); reject(new Error('Upload could not reach the local server.')); };
    xhr.onabort = () => { cleanup(); reject(new DOMException('Upload cancelled.', 'AbortError')); };
    xhr.onload = () => {
      cleanup();
      if (xhr.status < 200 || xhr.status >= 300) {
        try {
          const error = JSON.parse(xhr.responseText) as { message?: string };
          reject(new ApiRequestError(xhr.status, 'upload_failed', error.message ?? `Upload failed (${xhr.status}).`));
        } catch {
          reject(new ApiRequestError(xhr.status, 'upload_failed', `Upload failed (${xhr.status}).`));
        }
        return;
      }
      resolve(JSON.parse(xhr.responseText) as Attachment);
    };
    xhr.send(file);
  });
}
export async function attachmentMeta(id: string): Promise<AttachmentMeta> { return request(`/api/v1/attachments/${encodeURIComponent(id)}/meta`); }
export async function attachmentStorage(): Promise<AttachmentStorage> { return request('/api/v1/attachments/storage'); }
export async function runAttachmentGc(): Promise<AttachmentStorage> { return request('/api/v1/attachments/gc', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{}' }); }
export async function deleteAttachment(id: string): Promise<void> { await request(`/api/v1/attachments/${encodeURIComponent(id)}`, { method: 'DELETE' }); }
export async function extractAttachment(id: string): Promise<{ extraction: AttachmentExtraction }> {
  return request(`/api/v1/attachments/${encodeURIComponent(id)}/extract`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: '{}'
  });
}

/** Library M001: saved files. Bytes stay in the attachment store. */
export type LibraryKind = 'image' | 'pdf' | 'document' | 'spreadsheet' | 'presentation' | 'text' | 'other';
export type LibraryOrigin = 'uploaded' | 'generated';
export type LibraryAsset = {
  id: string;
  attachment_id: string;
  origin: LibraryOrigin;
  kind: LibraryKind;
  title: string;
  source_conversation_id: string | null;
  source_conversation_title: string | null;
  source_message_id: string | null;
  source_run_id: string | null;
  favorite: boolean;
  saved_at_ms: number;
  deleted_at_ms: number | null;
  name: string;
  media_type: string;
  bytes: number;
  sha256: string;
};
export type LibraryStorage = {
  library_bytes: number;
  trash_bytes: number;
  library_objects: number;
  store_bytes: number;
  store_objects: number;
  limit_bytes: number;
  limit_objects: number;
};
export type LibraryQuery = {
  query?: string;
  kind?: LibraryKind;
  origin?: LibraryOrigin;
  favorite?: boolean;
  trashed?: boolean;
  limit?: number;
  offset?: number;
};
export type LibraryPurgeResult = { purged: boolean; freed_bytes: number };
export type LibraryTrashResult = { purged: number; freed_bytes: number };

export async function libraryAssets(query: LibraryQuery = {}): Promise<LibraryAsset[]> {  const params = new URLSearchParams();
  if (query.query) params.set('query', query.query);
  if (query.kind) params.set('kind', query.kind);
  if (query.origin) params.set('origin', query.origin);
  if (query.favorite) params.set('favorite', 'true');
  if (query.trashed) params.set('trashed', 'true');
  if (query.limit !== undefined) params.set('limit', String(query.limit));
  if (query.offset !== undefined) params.set('offset', String(query.offset));
  const suffix = params.toString();
  return request(`/api/v1/library/assets${suffix ? `?${suffix}` : ''}`);
}
/** Coding M004: one Library asset by id, for the `?asset=` focus link. */
export async function libraryAsset(id: string): Promise<LibraryAsset> {
  return request(`/api/v1/library/assets/${encodeURIComponent(id)}`);
}
export async function saveLibraryAsset(
  attachmentId: string
): Promise<{ asset: LibraryAsset; created: boolean }> {
  const response = await fetch('/api/v1/library/assets', {
    method: 'POST',
    headers: { Accept: 'application/json', 'Content-Type': 'application/json' },
    body: JSON.stringify({ attachment_id: attachmentId })
  });
  if (!response.ok) throw await apiErrorFromResponse(response, `Library save failed (${response.status}).`);
  return { asset: await response.json() as LibraryAsset, created: response.status === 201 };
}
export async function patchLibraryAsset(id: string, patch: { favorite: boolean }): Promise<LibraryAsset> {
  return request(`/api/v1/library/assets/${encodeURIComponent(id)}`, {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(patch)
  });
}
export async function trashLibraryAsset(id: string): Promise<LibraryAsset> {
  return request(`/api/v1/library/assets/${encodeURIComponent(id)}`, { method: 'DELETE' });
}
export async function restoreLibraryAsset(id: string): Promise<LibraryAsset> {
  return request(`/api/v1/library/assets/${encodeURIComponent(id)}/restore`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: '{}'
  });
}
export async function purgeLibraryAsset(id: string): Promise<LibraryPurgeResult> {
  return request(`/api/v1/library/assets/${encodeURIComponent(id)}/purge`, { method: 'DELETE' });
}
export async function emptyLibraryTrash(): Promise<LibraryTrashResult> {
  return request('/api/v1/library/trash/empty', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: '{}'
  });
}
export async function libraryStorage(): Promise<LibraryStorage> {
  return request('/api/v1/library/storage');
}
export async function eggsearchStatus(): Promise<EggsearchStatus> { return request('/api/v1/integrations/eggsearch'); }
export async function appSettings(): Promise<AppSettings> { return request('/api/v1/settings'); }
export async function toolsList(): Promise<ToolList> { return request('/api/v1/tools'); }
export async function updateTool(id: string, enabled: boolean): Promise<ToolRow> {
  return request(`/api/v1/tools/${encodeURIComponent(id)}`, {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ enabled })
  });
}
export async function resetTools(): Promise<ToolList> { return request('/api/v1/tools/reset', { method: 'POST' }); }
/** Bots M005: per-bot grants and exact-parameter MCP approvals. */
export async function botMcpCapabilities(id: string): Promise<BotMcpCapabilities> {
  return request('/api/v1/bots/' + encodeURIComponent(id) + '/mcp-capabilities');
}
export async function setBotMcpCapabilitiesPaused(id: string, capabilitiesPaused: boolean): Promise<{ capabilities_paused: boolean }> {
  return request('/api/v1/bots/' + encodeURIComponent(id) + '/mcp-capabilities', {
    method: 'PATCH', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ capabilities_paused: capabilitiesPaused })
  });
}
export async function grantBotMcpTool(id: string, serverId: string, toolName: string): Promise<BotMcpToolGrant> {
  return request('/api/v1/bots/' + encodeURIComponent(id) + '/mcp-grants', {
    method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ server_id: serverId, tool_name: toolName })
  });
}
export async function revokeBotMcpGrant(id: string, grantId: string): Promise<void> {
  await request<void>('/api/v1/bots/' + encodeURIComponent(id) + '/mcp-grants/' + encodeURIComponent(grantId), { method: 'DELETE' });
}
export async function approveBotMcpApproval(id: string, approvalId: string): Promise<BotMcpExecution> {
  return request('/api/v1/bots/' + encodeURIComponent(id) + '/mcp-approvals/' + encodeURIComponent(approvalId) + '/approve', { method: 'POST' });
}
export async function denyBotMcpApproval(id: string, approvalId: string): Promise<{ status: string }> {
  return request('/api/v1/bots/' + encodeURIComponent(id) + '/mcp-approvals/' + encodeURIComponent(approvalId) + '/deny', { method: 'POST' });
}

export async function mcpList(): Promise<McpPayload> { return request('/api/v1/mcp'); }
export async function addMcpServer(input: McpServerInput): Promise<McpPayload> {
  return request('/api/v1/mcp/servers', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(input)
  });
}
export async function patchMcpServer(id: string, input: McpServerPatch): Promise<McpPayload> {
  return request(`/api/v1/mcp/servers/${encodeURIComponent(id)}`, {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(input)
  });
}
export async function deleteMcpServer(id: string): Promise<void> {
  await request<void>(`/api/v1/mcp/servers/${encodeURIComponent(id)}`, { method: 'DELETE' });
}
export async function reviewMcpServer(id: string): Promise<McpReview> {
  return request(`/api/v1/mcp/servers/${encodeURIComponent(id)}/review`, { method: 'POST' });
}
export async function approveMcpTool(id: string, tool: string, metadataHash: string): Promise<void> {
  await request<void>(`/api/v1/mcp/servers/${encodeURIComponent(id)}/tools/${encodeURIComponent(tool)}/approve`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ metadata_hash: metadataHash })
  });
}
export async function disableMcpTool(id: string, tool: string): Promise<void> {
  await request<void>(`/api/v1/mcp/servers/${encodeURIComponent(id)}/tools/${encodeURIComponent(tool)}/disable`, {
    method: 'POST'
  });
}
export async function setMcpKillSwitch(enabled: boolean): Promise<{ enabled: boolean }> {
  return request('/api/v1/mcp/kill-switch', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ enabled })
  });
}
export async function getMcpConsent(conversationId: string): Promise<{ allowed: boolean }> {
  return request(`/api/v1/conversations/${encodeURIComponent(conversationId)}/mcp-consent`);
}
export async function setMcpConsent(conversationId: string, allowed: boolean): Promise<{ allowed: boolean }> {
  return request(`/api/v1/conversations/${encodeURIComponent(conversationId)}/mcp-consent`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ allowed })
  });
}
export async function updateAppSettings(input: Partial<AppSettings>): Promise<AppSettings> { return request('/api/v1/settings', { method: 'PATCH', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(input) }); }
/** Integration M014: deletes the dedicated browser profile. Refused while a run holds it. */
export async function resetBrowserProfile(): Promise<{ reset: boolean }> { return request('/api/v1/browser/profile/reset', { method: 'POST' }); }
export async function codingRuntime(): Promise<CodingRuntimeStatus> { return request('/api/v1/coding/runtime'); }
export async function codingRuntimeSetup(): Promise<CodingRuntimeStatus> { return request('/api/v1/coding/runtime/setup', { method: 'POST' }); }
export async function codingRuntimeRollback(version: string): Promise<CodingRuntimeStatus> { return request('/api/v1/coding/runtime/rollback', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ version }) }); }
export async function codingWorkspaces(includeDeleted = false): Promise<CodingWorkspaceList> { return request(`/api/v1/coding/workspaces?include_deleted=${includeDeleted ? 'true' : 'false'}`); }
export async function createCodingWorkspace(input: { title?: string; conversation_id?: string } = {}): Promise<CodingWorkspace> { return request('/api/v1/coding/workspaces', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(input) }); }
export async function codingWorkspace(id: string): Promise<CodingWorkspace> { return request(`/api/v1/coding/workspaces/${encodeURIComponent(id)}`); }
export async function startCodingWorkspace(id: string): Promise<CodingWorkspace> { return request(`/api/v1/coding/workspaces/${encodeURIComponent(id)}/start`, { method: 'POST' }); }
export async function stopCodingWorkspace(id: string): Promise<CodingWorkspace> { return request(`/api/v1/coding/workspaces/${encodeURIComponent(id)}/stop`, { method: 'POST' }); }
export async function deleteCodingWorkspace(id: string): Promise<{ deleted: boolean }> { return request(`/api/v1/coding/workspaces/${encodeURIComponent(id)}`, { method: 'DELETE' }); }
export async function codingWorkspaceFiles(id: string, path = ''): Promise<CodingWorkspaceFiles> { return request(`/api/v1/coding/workspaces/${encodeURIComponent(id)}/files?path=${encodeURIComponent(path)}`); }
export async function deleteCodingWorkspaceFiles(id: string, paths: string[]): Promise<CodingWorkspaceFilesDeleteResult> { return request(`/api/v1/coding/workspaces/${encodeURIComponent(id)}/files`, { method: 'DELETE', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ paths }) }); }
export async function measureCodingWorkspace(id: string): Promise<CodingWorkspace> { return request(`/api/v1/coding/workspaces/${encodeURIComponent(id)}/measure`, { method: 'POST' }); }
export async function probeCodingWorkspace(id: string): Promise<CodingWorkspaceProbe> { return request(`/api/v1/coding/workspaces/${encodeURIComponent(id)}/probe`, { method: 'POST' }); }
export async function codingWorkspaceStorage(): Promise<CodingWorkspaceStorage> { return request('/api/v1/coding/workspaces/storage'); }
/**
 * Coding M004: mint a one-hour preview grant. The returned `url` is relative to
 * the sandbox preview origin advertised by `CodingRuntimeStatus.preview_origin`.
 */
export async function codingArtifactPreview(id: string): Promise<CodingPreviewGrant> {
  return request(`/api/v1/coding/artifacts/${encodeURIComponent(id)}/preview`, { method: 'POST' });
}
/** Coding M004: soft-delete the artifact row from chat and revoke its previews. */
export async function removeCodingArtifact(id: string): Promise<{ removed: boolean }> {
  return request(`/api/v1/coding/artifacts/${encodeURIComponent(id)}`, { method: 'DELETE' });
}
export async function searchWeb(id: string, query: string): Promise<{ results: WebEvidence[]; warnings: string[] }> { return request(`/api/v1/conversations/${encodeURIComponent(id)}/web-search`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ query, max_results: 5 }) }); }
export async function conversationEvidence(id: string): Promise<WebEvidence[]> { return request(`/api/v1/conversations/${encodeURIComponent(id)}/evidence`); }
export async function fetchEvidence(id: string, evidenceId: string): Promise<WebEvidence> { return request(`/api/v1/conversations/${encodeURIComponent(id)}/evidence/${encodeURIComponent(evidenceId)}/fetch`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{}' }); }
export async function startRun(id: string, body: { user_content: string; tool?: 'deepresearch'; attachment_ids?: string[]; evidence_ids?: string[]; model_connection_id: string; model_id: string; thinking_level?: string | null }): Promise<Run> {
  return request(`/api/v1/conversations/${encodeURIComponent(id)}/runs`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
}
export async function cancelRun(id: string): Promise<Run> {
  return request(`/api/v1/runs/${encodeURIComponent(id)}/cancel`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{}' });
}
export async function retryRun(id: string): Promise<Run> {
  return request(`/api/v1/runs/${encodeURIComponent(id)}/retry`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{}' });
}

export async function streamRunEvents(id: string, after: number, signal: AbortSignal, onEvent: (event: GenerationEvent) => void): Promise<number> {
  return streamGenerationEvents(`/api/v1/runs/${encodeURIComponent(id)}/events?after=${after}`, signal, onEvent, 'Run');
}

async function streamGenerationEvents(url: string, signal: AbortSignal, onEvent: (event: GenerationEvent) => void, label: string): Promise<number> {
  const response = await fetch(url, { signal, headers: { Accept: 'text/event-stream' } });
  if (!response.ok) throw await apiErrorFromResponse(response, `${label} stream failed (${response.status}).`);
  if (!response.body) throw new ApiRequestError(response.status, 'stream_unavailable', `${label} stream failed (${response.status}).`);
  const reader = response.body.getReader();
  const decoder = new TextDecoder();
  let buffer = '';
  let count = 0;
  while (true) {
    const { value, done } = await reader.read();
    buffer += decoder.decode(value, { stream: !done });
    let boundary: number;
    while ((boundary = buffer.indexOf('\n\n')) >= 0) {
      const frame = buffer.slice(0, boundary).replace(/\r/g, '');
      buffer = buffer.slice(boundary + 2);
      const data = frame.split('\n').filter(line => line.startsWith('data:')).map(line => line.slice(5).replace(/^ /, '')).join('\n');
      if (data) { onEvent(JSON.parse(data) as GenerationEvent); count += 1; }
    }
    if (done) break;
  }
  return count;
}

async function request<T>(url: string, init?: RequestInit): Promise<T> {
  const response = await fetch(url, { ...init, headers: { Accept: 'application/json', ...init?.headers } });
  if (response.status === 204) return undefined as T;
  if (!response.ok) throw await apiErrorFromResponse(response, `Local server request failed (${response.status}).`);
  return response.json() as Promise<T>;
}

/** A 202 request whose body is not the source of truth; callers refetch the list. */
async function requestAccepted(url: string): Promise<void> {
  const response = await fetch(url, { method: 'POST', headers: { Accept: 'application/json' } });
  if (!response.ok) throw await apiErrorFromResponse(response, `Local server request failed (${response.status}).`);
}

async function apiErrorFromResponse(response: Response, fallback: string): Promise<ApiRequestError> {
  let code = 'request_failed';
  let message = fallback;
  let retryAfterMs: number | undefined;
  try {
    const error = await response.json() as ApiError;
    if (error.code) code = error.code;
    if (error.message) message = error.message;
    if (typeof error.retry_after_ms === 'number'
      && Number.isFinite(error.retry_after_ms)
      && error.retry_after_ms >= 0) {
      retryAfterMs = Math.min(error.retry_after_ms, 60_000);
    }
  } catch { /* Keep the bounded generic status message. */ }
  return new ApiRequestError(response.status, code, message, retryAfterMs);
}

/** Pets M002: the pet sheets the owner brought with them. */
export type PetRecord = {
  id: string;
  name: string;
  description: string;
  sprite_version_number: number;
  atlas: {
    columns: number;
    rows: number;
    cell_width: number;
    cell_height: number;
    width: number;
    height: number;
  };
};

/** The pets the owner brought, as the server holds them. */
export async function listPets(): Promise<PetRecord[]> {
  return request('/api/v1/pets');
}

/** Where the sheet of an uploaded pet is served from. */
export function petSpritesheetUrl(id: string): string {
  return `/api/v1/pets/${encodeURIComponent(id)}/spritesheet`;
}

/**
 * Bring a pet sheet to the server.
 *
 * The sheet is the body of the request and the name rides in the query, so
 * one request installs one pet and the server never has to read a multipart
 * body it does not need.
 */
export async function uploadPet(file: File, name: string, description = ''): Promise<PetRecord> {
  const params = new URLSearchParams({ name });
  if (description) params.set('description', description);
  const response = await fetch(`/api/v1/pets?${params.toString()}`, {
    method: 'POST',
    headers: {
      'Content-Type': file.type || 'application/octet-stream',
      Accept: 'application/json'
    },
    body: file
  });
  if (!response.ok) {
    throw await apiErrorFromResponse(response, `The pet could not be added (${response.status}).`);
  }
  return response.json() as Promise<PetRecord>;
}

/** Take a pet away again. */
export async function deletePet(id: string): Promise<void> {
  await request(`/api/v1/pets/${encodeURIComponent(id)}`, { method: 'DELETE' });
}
