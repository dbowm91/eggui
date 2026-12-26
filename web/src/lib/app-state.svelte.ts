import { tick } from 'svelte';
import {
  changePassword as changePasswordApi,
  fetchSession,
  login as loginApi,
  logout as logoutApi,
  type AuthFailure
} from './auth-client';
import type { AuthSession } from './client-api.generated';
import {
  checkConnection,
  codingRuntime as fetchCodingRuntime,
  codingRuntimeSetup,
  codingRuntimeRollback,
  codingWorkspaceFiles as fetchCodingWorkspaceFiles,
  codingWorkspaces as fetchCodingWorkspaces,
  codingWorkspaceStorage as fetchCodingWorkspaceStorage,
  codingArtifactPreview as fetchCodingArtifactPreview,
  removeCodingArtifact as removeCodingArtifactApi,
  createCodingWorkspace as createCodingWorkspaceApi,
  deleteCodingWorkspace as deleteCodingWorkspaceApi,
  deleteCodingWorkspaceFiles as deleteCodingWorkspaceFilesApi,
  measureCodingWorkspace as measureCodingWorkspaceApi,
  probeCodingWorkspace as probeCodingWorkspaceApi,
  startCodingWorkspace as startCodingWorkspaceApi,
  stopCodingWorkspace as stopCodingWorkspaceApi,
  answerQuestion as answerQuestionApi,
  conversationQuestions as fetchConversationQuestions,
  clearMemories as clearMemoriesApi,
  connections as fetchConnections,
  conversations as fetchConversations,
  conversationsInFolder as fetchConversationsInFolder,
  searchMessages,
  rebuildSearchIndex,
  rebuildMemoryIndex as rebuildMemoryIndexApi,
  folders as fetchFolders,
  createFolder as createFolderApi,
  updateFolder as updateFolderApi,
  deleteFolder as deleteFolderApi,
  updateOrganization,
  assignFolder,
  unfileConversation,
  getDraft,
  saveDraft as saveDraftApi,
  clearDraft as clearDraftApi,
  exportBundle,
  importBundle,
  resetBrowserProfile as resetBrowserProfileApi,
  conversation as fetchConversation,
  conversationContext as fetchConversationContext,
  conversationWidgetSnapshots,
  writeWidgetSnapshot as writeWidgetSnapshotApi,
  plugins as fetchPlugins,
  addPlugin as addPluginApi,
  patchPlugin as patchPluginApi,
  deletePlugin as deletePluginApi,
  testPlugin as testPluginApi,
  pluginTools as fetchPluginTools,
  pluginUiResource as fetchPluginUiResource,
  callPluginTool as callPluginToolApi,
  createPluginUiSession,
  releasePluginUiSession as releasePluginUiSessionApi,
  createConversation,
  editMessage as createEditMessage,
  branchMessage,
  generateFromMessage,
  regenerateMessage,
  selectBranch,
  cancelRun,
  deleteConnection,
  deleteConversation,
  deleteMemory as deleteMemoryApi,
  createMemory as createMemoryApi,
  updateMemory as updateMemoryApi,
  memories as fetchMemories,
  memoryStatus as fetchMemoryStatus,
  consolidateMemories as consolidateMemoriesApi,
  memorySummaries as fetchMemorySummaries,
  health,
  latestRun,
  models as fetchModels,
  saveConnection,
  uploadAttachment,
  deleteAttachment,
  extractAttachment as extractAttachmentApi,
  attachmentMeta as fetchAttachmentMeta,
  attachmentStorage as fetchAttachmentStorage,
  runAttachmentGc as runAttachmentGcApi,
  eggsearchStatus,
  appSettings,
  updateAppSettings,
  searchWeb,
  conversationEvidence,
  fetchEvidence,
  patchConversation,
  retryRun as createRetryRun,
  startRun,
  streamRunEvents,
  subscribeToWorkspaceEvents,
  ApiRequestError,
  type Conversation,
  type ConversationDetail,
  type ConversationContext,
  type Message,
  type QuestionAnswer,
  type QuestionAnswerResult,
  type QuestionSet,
  type EggsearchStatus,
  type EggsearchProviderStatus,
  type AppSettings,
  type CodingRuntimeStatus,
  type CodingDelegationSettings,
  type CodingImageStatus,
  type CodingNetworkMode,
  type CodingArtifactPart,
  type DocumentPart,
  type CodingPreviewGrant,
  type CodingResultPart,
  type CodingWorkspace,
  type CodingWorkspaceFiles,
  type CodingWorkspaceFilesDeleteResult,
  type CodingWorkspaceSettings,
  type CodingWorkspaceStorage,
  type Connection,
  type GenerationEvent,
  type Model,
  type SearchResult,
  type Folder,
  type FolderPatch,
  type ImportPreviewCounts,
  type PortableBundle,
  type Attachment,
  type AttachmentExtraction,
  type AttachmentCapabilityValue,
  type AttachmentStorage,
  type BotContinuity,
  type BotContextPreview,
  type BotCheck,
  type BotCheckPatch,
  type BotRecord,
  type BotWakeRecord,
  type LibraryAsset,
  type ImageCapability,
  type WebEvidence,
  type Run,
  type MemoryInput,
  type MemoryItem,
  type MemoryPatch,
  type MemoryListEntry,
  type MemoryListQuery,
  type MemoryMaintenanceCounts,
  type MemoryMode,
  type MemoryScope,
  type MemorySourceRef,
  type MemoryStatusOverview,
  type MemoryStatusTarget,
  type MemorySummariesOverview,
  type PluginAddInput,
  type PluginCallResult,
  type PluginPatchInput,
  type PluginSummary,
  type PluginTool,
  type PluginTools,
  type PluginUiSession,
  type ResearchAudit,
  type ResearchPaperExport,
  type ResearchBundlePart,
  type WebSearchTier,
  type WidgetPart,
  type WidgetSnapshot,
  type WidgetSnapshotInput,
  type WidgetSnapshotRow,
  type WorkEvent,
  getMcpConsent,
  setMcpConsent
} from './api';
import {
  retrySnapshotWrite,
  snapshotWriteStatusClass,
  type SnapshotWriteRetryOptions
} from './data/snapshot';
import { toasts } from './toasts.svelte';
import { scheduledState } from './scheduled-state.svelte';
import { botsState } from './bots-state.svelte';
import { petState } from './pets/pet-state.svelte';
import { petLibrary } from './pets/pet-library.svelte';
import { ownerQueueState } from './owner-queue-state.svelte';
import { agentsState } from './agents-state.svelte';
import { spaceState } from './space-state.svelte';
import { libraryState } from './library-state.svelte';
import { confirmDialog } from './confirm.svelte';
import { codingWorkspaceErrorMessage } from './coding-workspaces';
import { codingResultFromContent } from './coding-delegation';
import {
  codingArtifactContinuePrompt,
  codingArtifactsFromContent,
  normalizePreviewOrigin,
  parsePreviewGrant
} from './coding-artifacts';
import { documentsFromContent } from './documents';
import { router, type Route } from './router.svelte';
import { theme } from './theme.svelte';
import { libraryAttachment } from './library';
import { renderMarkdown } from './markdown';
import { rewriteAttachmentCitations, type CitationAttachment } from './attachment-citations';
import { splitDeepResearchMention } from './tools';
import {
  PROJECT_CHAT_PREVIEW,
  PROJECT_CHAT_STEP,
  PROJECT_HOME_PAGE,
  applySidebarWidth,
  browserStorage,
  clampSidebarWidth,
  readSidebarSections,
  readSidebarWidth,
  writeSidebarSections,
  writeSidebarWidth,
  type SidebarSectionId,
  type SidebarSectionState
} from './sidebar-preferences';
import {
  countProjectMemories,
  emptyMemoryDraft,
  memoryDraftErrorMessages,
  memoryListLimit,
  memoryModeLabels,
  parseMemorySources,
  type MemoryDraft,
  type ProjectMemoryCount
} from './memory';
import {
  messageGaps as parseMessageGaps,
  messageIncomplete as parseMessageIncomplete,
  messageResearchBundles as parseMessageResearchBundles
} from './message-parts';
import {
  messageCopyText as parseMessageCopyText,
  messageSourceText as parseMessageSourceText
} from './markdown-segments';
import { liveWidgetPart, parseWidgetParts, MAX_MESSAGE_WIDGETS } from './plugins';
import { clearWidgetConsent, clearWidgetLinkAttribution } from './plugin-bridge';
import { clearWidgetLinkThrottle } from './link-throttle';
import { workEventsByAspect as groupWorkEventsByAspect } from './work-events';
import { visibleMessages } from './wake-brief';

type ConnectionForm = {
  name: string;
  base_url: string;
  models_url: string;
  api_key_env: string;
  api_key: string;
  clear_credentials: boolean;
  send_opencode_session: boolean;
};

type ConversationContextView = ConversationContext;

type ProviderPreset = 'ollama' | 'lmstudio' | 'opencode' | 'custom';

const terminalStatuses = ['completed', 'cancelled', 'failed', 'interrupted'];
const defaultWebSearchMaxTier: WebSearchTier = 'thorough';
const defaultWebSearchStandardDeadline = 180;
const defaultWebSearchThoroughDeadline = 600;
const defaultDeepResearchDeadlineMinutes = 20;
const defaultWebSearchSubagentMaxGlobal = 10;
const defaultWebSearchSubagentMaxPerRun = 3;
const maxWebSearchSubagentModelChars = 300;

export type AttachmentUpload = {
  id: string;
  name: string;
  percent: number;
  /** `reading` means the bytes are stored and the server is extracting text. */
  status: 'uploading' | 'reading' | 'failed';
  error?: string;
};

export type AttachmentUsage = {
  files: Array<{
    alias: string;
    attachment_id: string;
    name: string;
    page_start: number | null;
    page_end: number | null;
  }>;
};

/** Upload contract. */
export const maxAttachmentsPerMessage = 8;
export const maxAttachmentBytes = 25 * 1024 * 1024;
const maxConcurrentUploads = 3;

const imageExtensions = new Set(['png', 'jpg', 'jpeg', 'gif', 'webp']);
const imageMediaTypes = new Set(['image/png', 'image/jpeg', 'image/gif', 'image/webp']);

function isImageFile(file: File): boolean {
  if (imageMediaTypes.has(file.type.toLowerCase())) return true;
  const extension = file.name.split('.').pop()?.toLowerCase() ?? '';
  return imageExtensions.has(extension);
}


function boundedInteger(value: number, minimum: number, maximum: number, fallback: number): number {
  return Number.isInteger(value) && value >= minimum && value <= maximum ? value : fallback;
}

/** Settings may arrive as absent, so the bound accepts an unknown value. */
function boundedSetting(value: unknown, minimum: number, maximum: number, fallback: number): number {
  return typeof value === 'number' && Number.isInteger(value) && value >= minimum && value <= maximum ? value : fallback;
}

function boundedMultipleOf256(value: unknown, minimum: number, maximum: number, fallback: number): number {
  if (typeof value !== 'number' || !Number.isInteger(value)) return fallback;
  return value >= minimum && value <= maximum && value % 256 === 0 ? value : fallback;
}

/** String settings may arrive absent or malformed. */
function boundedTextSetting(value: unknown, fallback: string, maximum: number): string {
  if (typeof value !== 'string') return fallback;
  const characters = Array.from(value.trim());
  return characters.length > maximum ? characters.slice(0, maximum).join('') : characters.join('');
}
const emptyConnectionForm = (): ConnectionForm => ({
  name: '',
  base_url: 'http://127.0.0.1:11434/v1',
  models_url: '',
  api_key_env: '',
  api_key: '',
  clear_credentials: false,
  send_opencode_session: false
});

function afterFrame(callback: () => void) {
  if (typeof requestAnimationFrame === 'function') requestAnimationFrame(callback);
  else setTimeout(callback, 0);
}

function isSnapshotScalar(value: unknown): value is string | number | boolean | null {
  return value === null || typeof value === 'string' || typeof value === 'boolean'
    || (typeof value === 'number' && Number.isFinite(value));
}

function sanitizeWidgetSnapshot(value: unknown): WidgetSnapshot | null {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return null;
  const candidate = value as Partial<WidgetSnapshot>;
  if (typeof candidate.message_id !== 'string' || !candidate.message_id || candidate.message_id.length > 200) return null;
  if (typeof candidate.widget_id !== 'string' || !/^chart-[0-9a-f]{16}$/.test(candidate.widget_id)) return null;
  if (typeof candidate.spec_sha256 !== 'string' || !/^[0-9a-f]{64}$/.test(candidate.spec_sha256)) return null;
  if (!Array.isArray(candidate.columns) || candidate.columns.length > 64) return null;
  const columns = candidate.columns.filter((column): column is string => typeof column === 'string' && column.length > 0 && column.length <= 128);
  if (columns.length !== candidate.columns.length || new Set(columns).size !== columns.length) return null;
  if (!Array.isArray(candidate.rows) || candidate.rows.length > 2_000) return null;
  const rows: WidgetSnapshotRow[] = [];
  for (const row of candidate.rows) {
    if (!row || typeof row !== 'object' || Array.isArray(row)) return null;
    const clean: WidgetSnapshotRow = Object.create(null) as WidgetSnapshotRow;
    for (const [key, cell] of Object.entries(row as Record<string, unknown>)) {
      if (!columns.includes(key) || !isSnapshotScalar(cell)) return null;
      clean[key] = cell;
    }
    rows.push(clean);
  }
  if (typeof candidate.row_count !== 'number' || !Number.isInteger(candidate.row_count)
    || candidate.row_count < 0 || candidate.row_count > 2_000 || rows.length > candidate.row_count) return null;
  if (candidate.truncated !== true && candidate.truncated !== false) return null;
  if (!candidate.truncated && candidate.row_count !== rows.length) return null;
  if (typeof candidate.computed_at_ms !== 'number' || !Number.isFinite(candidate.computed_at_ms)) return null;
  if (JSON.stringify(columns).length + JSON.stringify(rows).length > 256 * 1024) return null;
  return {
    message_id: candidate.message_id,
    widget_id: candidate.widget_id,
    spec_sha256: candidate.spec_sha256,
    columns,
    rows,
    row_count: candidate.row_count,
    truncated: candidate.truncated,
    computed_at_ms: candidate.computed_at_ms
  };
}

function sanitizeWidgetSnapshots(value: unknown): Record<string, WidgetSnapshot> {
  const snapshots: Record<string, WidgetSnapshot> = Object.create(null) as Record<string, WidgetSnapshot>;
  if (!Array.isArray(value)) return snapshots;
  for (const item of value.slice(0, 200)) {
    const snapshot = sanitizeWidgetSnapshot(item);
    if (!snapshot) continue;
    const key = `${snapshot.message_id}:${snapshot.widget_id}`;
    if (snapshots[key]) continue;
    snapshots[key] = snapshot;
  }
  return snapshots;
}

export /** The agent sections of a bundle are only present in the newer export formats,
 * so the preview names them when the server counted them. */
function describeAgentImport(p: ImportPreviewCounts): string {
  const parts: string[] = [];
  if (p.bots) parts.push(`${p.bots} root bots`);
  if (p.agents) parts.push(`${p.agents} agents (${p.leads ?? 0} leads, ${p.subagents ?? 0} subagents)`);
  if (p.task_groups) parts.push(`${p.task_groups} task groups`);
  if (p.task_items) parts.push(`${p.task_items} work items`);
  if (p.agent_messages) parts.push(`${p.agent_messages} agent messages`);
  if (p.agent_notes) parts.push(`${p.agent_notes} notes`);
  if (p.blackboard_entries) parts.push(`${p.blackboard_entries} blackboard entries`);
  if (p.unowned_agents) parts.push(`${p.unowned_agents} agents without a parent`);
  if (p.archived_ephemeral) parts.push(`${p.archived_ephemeral} ephemeral agents archived`);
  return parts.length ? ' ' + parts.join(', ') + '.' : '';
}

class AppState {
  online = $state(false);
  booting = $state(true);
  bootError = $state('');
  /// The account boundary. The session resolves before any content is
  /// loaded, so the shell never renders for a signed-out client.
  session = $state<AuthSession | null>(null);
  authResolved = $state(false);
  authBusy = $state(false);
  authError = $state<AuthFailure | null>(null);
  offlineReason = $state<'browser-offline' | 'server-unavailable' | ''>('');
  retrying = $state(false);

  connections = $state<Connection[]>([]);
  modelsByConnection = $state<Record<string, Model[]>>({});
  checkingId = $state('');
  defaultModel = $state('');
  favoriteModels = $state<string[]>([]);
  /** Remembered thinking level per `connection:model`. */
  thinkingByModel = $state<Record<string, string>>({});

  conversations = $state<Conversation[]>([]);
  folders = $state<Folder[]>([]);
  showArchived = $state(false);

  /** Project that will own the next chat created from the blank composer. */
  draftFolderId = $state<string | null>(null);
  /** Session-only sidebar expansion: project id → number of chats shown. */
  projectChatLimits = $state<Record<string, number>>({});

  projectHomeId = $state('');
  projectHomeChats = $state<Conversation[]>([]);
  projectHomeLoading = $state(false);
  projectHomeExhausted = $state(false);
  projectHomeError = $state('');
  private projectHomeRequest = 0;

  sidebarWidth = $state(readSidebarWidth(browserStorage()));
  sidebarSections = $state<SidebarSectionState>(readSidebarSections(browserStorage()));

  selectedConversationId = $state('');
  /**
   * A conversation held by a surface that is not the chat route.
   *
   * The Space page pane opens a page chat beside the page, so the route stays
   * on the page and the route sync would clear the selection the pane owns.
   * The lease names the conversation that surface holds, and the clear path
   * leaves it alone until the surface releases it.
   */
  conversationLease = $state('');
  conversationDetail = $state<ConversationDetail | null>(null);
  effectiveContext = $state<ConversationContextView | null>(null);
  loadingConversationId = $state('');
  selectedConnectionId = $state('');
  selectedModelId = $state('');
  messageDraft = $state('');
  /**
   * The conversation the composer text belongs to. It stays empty while the
   * text is unclaimed — typed before any conversation was selected — so a
   * conversation load can tell the owner's typing from a stale draft and
   * never replace what someone wrote.
   */
  draftOwnerId = $state('');
  activeRun = $state<Run | null>(null);
  liveText = $state('');
  widgetSnapshots = $state<Record<string, WidgetSnapshot>>({});
  /** Live plugin widgets emitted by `widget_ready` during the current run. */
  liveWidgets = $state<WidgetPart[]>([]);
  liveReasoning = $state('');
  usage = $state<{ input: number | null; output: number | null }>({ input: null, output: null });
  runError = $state('');
  toolActivity = $state('');
  workEvents = $state<WorkEvent[]>([]);
  runStartedAt = $state<number | null>(null);
  runFinishedAt = $state<number | null>(null);
  stopping = $state(false);

  editingTitle = $state(false);
  titleDraft = $state('');
  editingMessageId = $state('');
  /**
   * The pre-edit composer draft, held aside while editing a past prompt so
   * cancelling, switching chats, or submitting the edit can put it back.
   */
  private editDraftBackup: { content: string; ownerId: string } | null = null;

  documentViewer = $state<{ attachmentId: string; name: string; page: number | null } | null>(null);
  pendingAttachments = $state<Attachment[]>([]);
  attachmentUploads = $state<AttachmentUpload[]>([]);
  attachmentCapabilities = $state<Record<string, AttachmentCapabilityValue>>({});
  attachmentStorage = $state<AttachmentStorage | null>(null);
  attachmentStorageBusy = $state(false);
  private uploadControllers = new Map<string, AbortController>();
  private uploadFilesById = new Map<string, File>();

  eggsearchEnabled = $state(false);
  eggsearchBusy = $state(false);
  eggsearchConfigured = $state(false);
  webSearchEnabled = $state(true);
  webSearchDegradedFallback = $state(true);
  webSearchRecoveryBusy = $state('');
  webSearchSettingBusy = $state(false);
  webSearchMaxTier = $state<WebSearchTier>(defaultWebSearchMaxTier);
  webSearchStandardDeadline = $state(defaultWebSearchStandardDeadline);
  webSearchThoroughDeadline = $state(defaultWebSearchThoroughDeadline);
  deepResearchDeadlineMinutes = $state(defaultDeepResearchDeadlineMinutes);
  deepResearchDeadlineBusy = $state(false);
  webSearchResolverDomains = $state('');
  webSearchAdvancedBusy = $state(false);
  webSearchSubagentEnabled = $state(true);
  webSearchSubagentModel = $state('');
  webSearchSubagentMaxGlobal = $state(defaultWebSearchSubagentMaxGlobal);
  webSearchSubagentMaxPerRun = $state(defaultWebSearchSubagentMaxPerRun);
  webSearchSubagentBusy = $state(false);
  eggsearchMessage = $state('');
  eggsearchTools = $state<string[]>([]);
  eggsearchEndpoint = $state('');
  eggsearchVersion = $state('');
  eggsearchReadiness = $state('unavailable');
  eggsearchCacheAgeMs = $state<number | null>(null);
  eggsearchLastProbeMs = $state<number | null>(null);
  eggsearchLastOkAtMs = $state<number | null>(null);
  eggsearchLastError = $state('');
  eggsearchProviderStatusError = $state('');
  eggsearchProviders = $state<EggsearchProviderStatus[]>([]);
  webSearchQuery = $state('');
  webSearchBusy = $state(false);
  webEvidence = $state<WebEvidence[]>([]);
  selectedEvidenceIds = $state<string[]>([]);
  webWarnings = $state<string[]>([]);

  memoryEnabled = $state(true);
  // File tools are a workspace setting, default on.
  attachmentToolsEnabled = $state(true);
  attachmentToolsBusy = $state(false);
  // Image generation and read-aloud media settings. Both stay off or empty
  // until the owner picks a connection and model (and voice for read-aloud).
  imageGenerationEnabled = $state(false);
  imageGenerationConnectionId = $state('');
  imageGenerationModel = $state('');
  imageGenerationBusy = $state(false);
  ttsConnectionId = $state('');
  ttsModel = $state('');
  ttsVoice = $state('');
  readAloudBusy = $state(false);
  // The browser master switch is default off. The dedicated
  // profile is separate from the owner's browser profile.
  browserEnabled = $state(false);
  browserHeaded = $state(false);
  browserAttachLive = $state(false);
  browserAllowedHosts = $state<string[]>([]);
  browserInstalled = $state<string | null>(null);
  browserBusy = $state(false);
  browserSettingBusy = $state(false);
  browserResetBusy = $state(false);
  // Settings, mirrored from the server.
  scheduledTasksEnabled = $state(true);
  scheduledTaskModelCreation = $state(true);
  taskNotificationsEnabled = $state(true);
  taskTimezone = $state('');
  scheduledSettingsBusy = $state('');
  // The global switch that gates scheduled page refresh. Manual
  // 'Refresh now' on a page is an explicit owner action and is never gated.
  spaceRefreshEnabled = $state(false);
  // The local VM runtime, mirrored from the server.
  codingEnabled = $state(true);
  codingRuntime = $state<CodingRuntimeStatus | null>(null);
  codingBusy = $state('');
  codingError = $state('');
  // The workspace manager. Loaded when the dialog opens, never at boot.
  codingWorkspaces = $state<CodingWorkspace[]>([]);
  codingWorkspacesIncludeDeleted = $state(false);
  codingWorkspacesLoading = $state(false);
  codingWorkspacesLoaded = $state(false);
  codingWorkspacesError = $state('');
  codingWorkspaceStorage = $state<CodingWorkspaceStorage | null>(null);
  codingWorkspaceBusy = $state('');
  codingWorkspaceManagerOpen = $state(false);
  codingWorkspaceFiles = $state<CodingWorkspaceFiles | null>(null);
  codingWorkspaceFilesPath = $state('');
  codingWorkspaceFilesBusy = $state(false);
  codingWorkspaceFilesError = $state('');
  codingWorkspaceSettingsBusy = $state('');
  codingWorkspaceTtlDays = $state(0);
  codingMaxWorkspaces = $state(8);
  codingMaxRunningWorkspaces = $state(2);
  codingIdleStopMinutes = $state(15);
  codingWorkspaceCpus = $state(2);
  codingWorkspaceMemoryMb = $state(4096);
  codingWorkspaceHomeMb = $state(2048);
  /** CodeGG delegation. Mirrored from the server settings block. */
  codingDelegationSettingsBusy = $state('');
  codingModel = $state('');
  codingAgent = $state('build');
  codingNetworkMode = $state<CodingNetworkMode>('allow');
  codingProxyUrl = $state('');
  codingTurnTimeoutSeconds = $state(1_800);
  codingMaxCallsPerRun = $state(3);
  codingImage = $state<CodingImageStatus | null>(null);
  /**
   * Artifact ids the owner removed from chat in this session. The
   * server soft-deletes the row; the card hides immediately without a reload.
   */
  hiddenCodingArtifactIds = $state<string[]>([]);
  /** Set before opening the manager so the requested workspace row receives focus. */
  codingWorkspaceFocusId = $state('');
  private codingWorkspaceManagerTrigger: HTMLElement | null = null;
  memorySettingBusy = $state(false);
  memoryAutoCapture = $state(true);
  memorySensitiveAutoCapture = $state(false);
  memoryAutoCaptureBusy = $state(false);
  memorySensitiveAutoCaptureBusy = $state(false);
  memoryStatus = $state<MemoryStatusOverview | null>(null);
  memoryStatusLoading = $state(false);
  memoryStatusError = $state('');
  folderMemoryModeBusy = $state('');
  memories = $state<MemoryListEntry[]>([]);
  memoryQuery = $state('');
  memoryScopeFilter = $state<'all' | MemoryScope>('all');
  memoryStatusFilter = $state<'active' | 'superseded' | 'all' | 'cold'>('active');
  memoryLoading = $state(false);
  memoryError = $state('');
  memoryLifecycleBusy = $state<Record<string, boolean>>({});
  memoryLifecycleError = $state<Record<string, string>>({});
  memoryRebuilding = $state(false);
  memoryClearTarget = $state('global');
  memoryClearBusy = $state(false);
  memoryConsolidateTarget = $state('global');
  memoryConsolidateBusy = $state(false);
  memorySummaries = $state<MemorySummariesOverview | null>(null);
  memorySummariesLoading = $state(false);
  memorySummariesError = $state('');
  memoryEditorOpen = $state(false);
  memoryDraft = $state<MemoryDraft>(emptyMemoryDraft());
  memoryEditorError = $state('');
  memoryEditorSaving = $state(false);

  instructionsDraft = $state('');
  instructionsSaving = $state(false);
  contextPanel = $state<'instructions' | 'sources' | 'details' | 'bot-context' | null>(null);
  /** A panel requested before its conversation finished loading. */
  private pendingContextPanel: { conversationId: string; panel: 'bot-context' } | null = null;
  /** A message the owner jumped to from a pet's bubble. */
  private pendingMessageJump: { conversationId: string; messageId: string } | null = null;
  memoryToggleBusy = $state(false);

  /** The pending question sets, keyed by question id. */
  pendingQuestions = $state<Record<string, QuestionSet>>({});
  questionErrors = $state<Record<string, string>>({});
  /** The question set whose answer is being sent, so the card can lock. */
  questionBusy = $state('');

  plugins = $state<PluginSummary[]>([]);
  pluginsLoading = $state(false);
  pluginsError = $state('');
  /** Per-chat MCP consent; new ordinary chat drafts default on. */
  mcpConsent = $state(true);
  mcpConsentLoading = $state(false);
  private mcpConsentConversationId = '';
  pluginAddBusy = $state(false);
  pluginBusyId = $state('');
  pluginsLoaded = $state(false);

  searchQuery = $state('');
  searchResults = $state<SearchResult[]>([]);
  searchOffset = $state(0);
  searchHasMore = $state(false);
  searchError = $state('');
  searchDialogOpen = $state(false);

  folderNameDraft = $state('');
  projectRenameId = $state('');
  projectRenameDraft = $state('');
  projectRenameBusy = $state(false);
  importFile = $state<File | null>(null);
  importBundleDraft = $state<PortableBundle | null>(null);
  importMode = $state<'merge' | 'replace'>('merge');
  /** The mode the validated draft/preview was checked under; null before validation. */
  importPreviewMode = $state<'merge' | 'replace' | null>(null);
  importPreview = $state('');
  importing = $state(false);

  sidebarOpen = $state(false);
  commandOpen = $state(false);
  connectionEditorOpen = $state(false);
  connectionEditorId = $state('');
  connectionSaving = $state(false);
  connectionHasCredentials = $state(false);
  connectionError = $state('');
  connectionForm = $state<ConnectionForm>(emptyConnectionForm());

  messageListElement = $state<HTMLDivElement | undefined>(undefined);
  autoFollowOutput = true;
  showJumpToLatest = $state(false);

  private bufferedText = '';
  private bufferedReasoning = '';
  private renderScheduled = false;
  private liveWidgetIds = new Set<string>();
  private draftSaveTimer: ReturnType<typeof setTimeout> | undefined;
  private generationPollTimer: ReturnType<typeof setInterval> | undefined;
  private monitorControllers = new Map<string, AbortController>();
  private snapshotWrites = new Set<string>();
  private memoryLoadToken = 0;
  private memoryStatusToken = 0;
  private started = false;
  private effectiveContextRequest = 0;
  private submissionInFlight = $state(false);
  private sendOwnerId = '';
  private webEvidenceToken = 0;
  private searchRequestToken = 0;
  private pluginActionToken = 0;
  private pluginsLoadToken = 0;
  private searchScope: { query: string; includeArchived: boolean } | null = null;
  private bootLoaded = false;
  private retryPromise: Promise<void> | null = null;
  private workspaceSubscription: (() => void) | null = null;
  private focusReturn: HTMLElement | null = null;
  private documentViewerFocusReturn: HTMLElement | null = null;
  /**
   * The chat composer's text and its owner, held aside while a
   * surface outside the chat route owns the selection.
   */
  private leasedDraft: { content: string; ownerId: string } | null = null;

  private onBrowserOffline = () => {
    this.online = false;
    this.offlineReason = 'browser-offline';
  };

  private onBrowserOnline = () => {
    void this.retryConnection();
  };

  get isGenerating(): boolean {
    return Boolean(this.activeRun && !terminalStatuses.includes(this.activeRun.status));
  }

  /** A send, retry or regenerate request is in flight; controls must not double-submit. */
  get submitting(): boolean {
    return this.submissionInFlight;
  }

  /** The live workspace count: the server summary when known, otherwise the loaded rows. */
  get codingWorkspaceLiveCount(): number {
    return this.codingWorkspaceStorage?.live
      ?? this.codingWorkspaces.filter(item => item.state !== 'deleted').length;
  }

  get codingWorkspaceRunningCount(): number {
    return this.codingWorkspaceStorage?.running
      ?? this.codingWorkspaces.filter(item => item.state === 'running').length;
  }

  get selectedConnection(): Connection | undefined {
    return this.connections.find(item => item.id === this.selectedConnectionId);
  }

  get selectedModel(): string {
    return this.selectedModelId;
  }

  get activeModels(): Model[] {
    return this.modelsByConnection[this.selectedConnectionId] ?? [];
  }

  get enabledPlugins(): PluginSummary[] {
    return this.plugins.filter(plugin => plugin.enabled);
  }

  get connectedPluginCount(): number {
    return this.plugins.filter(plugin => plugin.enabled && plugin.connected).length;
  }

  findPlugin(id: string): PluginSummary | undefined {
    return this.plugins.find(plugin => plugin.id === id);
  }

  /**
   * The pending question sets of the open conversation. A run that asked a
   * question is waiting, so the chat shows its card and the sidebar shows a
   * marker on the bot that asked.
   */
  get pendingQuestionList(): QuestionSet[] {
    const conversationId = this.selectedConversationId;
    if (!conversationId) return [];
    return Object.values(this.pendingQuestions).filter(
      set => set.conversation_id === conversationId
    );
  }

  /** True when a bot is waiting for the owner to answer a question. */
  botHasPendingQuestion(conversationId: string): boolean {
    return Object.values(this.pendingQuestions).some(
      set => set.conversation_id === conversationId
    );
  }

  /**
   * The messages the chat shows. A bot wake brief is server-authored context
   * rather than a turn the owner wrote, so it stays in the transcript the model
   * reads and never reaches the screen.
   */
  get visibleMessages(): Message[] {
    return visibleMessages(this.conversationDetail?.messages ?? []);
  }

  async loadEffectiveContext(conversationId: string, branchId: string) {
    if (this.selectedConversationId !== conversationId
      || this.conversationDetail?.conversation.selected_branch_id !== branchId) return;
    const requestId = ++this.effectiveContextRequest;
    const existing = this.effectiveContext;
    if (!existing || existing.conversation_id !== conversationId || existing.branch_id !== branchId) {
      this.effectiveContext = null;
    }
    try {
      const context = await fetchConversationContext(conversationId, branchId);
      if (requestId !== this.effectiveContextRequest
        || this.selectedConversationId !== conversationId
        || this.conversationDetail?.conversation.selected_branch_id !== branchId) return;
      this.effectiveContext = context;
    } catch {
      if (requestId === this.effectiveContextRequest
        && this.selectedConversationId === conversationId
        && this.conversationDetail?.conversation.selected_branch_id === branchId) {
        this.effectiveContext = null;
      }
    }
  }

  get contextKnown(): boolean {
    return this.effectiveContext?.source === 'last_run';
  }

  get contextMeasure(): ConversationContextView['measure'] | null {
    return this.effectiveContext?.measure ?? null;
  }

  get contextBytes(): number {
    return this.effectiveContext?.bytes ?? 0;
  }

  get contextLimitBytes(): number {
    return this.effectiveContext?.cap_bytes ?? 0;
  }

  get maxMessageBytes(): number {
    return this.effectiveContext?.max_message_bytes ?? 0;
  }

  get messageDraftOverLimit(): boolean {
    return this.maxMessageBytes > 0
      && new TextEncoder().encode(this.messageDraft).byteLength > this.maxMessageBytes;
  }

  get contextTokens(): number {
    return Math.ceil(this.contextBytes / 4);
  }

  get contextTokenLimit(): number {
    return Math.ceil(this.contextLimitBytes / 4);
  }

  get contextPercent(): number {
    if (!this.contextKnown || this.contextLimitBytes <= 0) return 0;
    return Math.min(100, Math.round((this.contextBytes / this.contextLimitBytes) * 100));
  }

  get canSend(): boolean {
    return this.online
      && Boolean(this.selectedConnectionId)
      && Boolean(this.selectedModelId)
      && (Boolean(splitDeepResearchMention(this.messageDraft).content.trim()) || this.pendingAttachments.length > 0)
      && !this.messageDraftOverLimit
      && !this.isGenerating
      && !this.submissionInFlight;
  }

  get selectedModelSummary(): Model | undefined {
    return (this.modelsByConnection[this.selectedConnectionId] ?? [])
      .find(model => model.id === this.selectedModelId);
  }

  /** Thinking levels the selected model advertises; empty means no control. */
  get selectedThinkingLevels(): string[] {
    return this.selectedModelSummary?.thinking?.levels ?? [];
  }

  /**
   * The level that will be sent. A remembered level that the current model no
   * longer advertises reads as Default instead of being sent unchecked.
   */
  get selectedThinkingLevel(): string {
    const key = `${this.selectedConnectionId}:${this.selectedModelId}`;
    const level = this.thinkingByModel[key] ?? '';
    return this.selectedThinkingLevels.includes(level) ? level : '';
  }

  setThinkingLevel(level: string) {
    if (!this.selectedConnectionId || !this.selectedModelId) return;
    const key = `${this.selectedConnectionId}:${this.selectedModelId}`;
    const next = { ...this.thinkingByModel };
    if (!level || !this.selectedThinkingLevels.includes(level)) delete next[key];
    else next[key] = level;
    this.thinkingByModel = next;
    this.store('eggui.thinking', JSON.stringify(next));
  }

  private rememberThinkingLevel(connectionId: string, modelId: string, level: string | null | undefined) {
    if (!level) return;
    const key = `${connectionId}:${modelId}`;
    if (this.thinkingByModel[key] === level) return;
    this.thinkingByModel = { ...this.thinkingByModel, [key]: level };
    this.store('eggui.thinking', JSON.stringify(this.thinkingByModel));
  }

  /**
   * Owner override > provider/env result from the model list > unknown. The
   * server resolves the same order at send time; this getter only decides
   * which controls the composer offers.
   */
  get selectedImageCapability(): ImageCapability {
    if (!this.selectedConnectionId || !this.selectedModelId) return 'unknown';
    const owner = this.attachmentCapabilities[`${this.selectedConnectionId}:${this.selectedModelId}`];
    if (owner === 'images_allowed') return 'allowed';
    if (owner === 'images_blocked') return 'blocked';
    return this.selectedModelSummary?.image_capability ?? 'unknown';
  }

  get selectedImageCapabilitySource(): string {
    if (!this.selectedConnectionId || !this.selectedModelId) return 'unknown';
    if (this.attachmentCapabilities[`${this.selectedConnectionId}:${this.selectedModelId}`]) return 'owner';
    return this.selectedModelSummary?.capability_source ?? 'unknown';
  }

  get imageAttachmentMessage(): string {
    if (this.selectedImageCapability === 'blocked') return 'This model does not accept images.';
    return 'This model is not marked as accepting images.';
  }

  get canAttachImages(): boolean {
    return this.selectedImageCapability === 'allowed';
  }

  get attachmentChipsFull(): boolean {
    return this.pendingAttachments.length + this.attachmentUploads.filter(item => item.status === 'uploading' || item.status === 'reading').length >= maxAttachmentsPerMessage;
  }


  get conversationMemoryOn(): boolean {
    return this.currentConversation?.memory_enabled !== false;
  }

  get activeConversations(): Conversation[] {
    return this.conversations.filter(item => !item.archived);
  }

  get pinnedConversations(): Conversation[] {
    return this.activeConversations.filter(item => item.pinned);
  }

  get recentConversations(): Conversation[] {
    // Project chats live under their project row; Recents is the unfiled list.
    return this.activeConversations.filter(item => !item.pinned && !item.folder_id);
  }

  get archivedConversations(): Conversation[] {
    return this.conversations.filter(item => item.archived);
  }

  /** Non-retired bots are first-class sidebar rows; retired bots live in Settings. */
  get bots(): BotRecord[] {
    return botsState.bots;
  }

  get activeBots(): BotRecord[] {
    return botsState.activeBots;
  }

  get retiredBots(): BotRecord[] {
    return botsState.retiredBots;
  }

  get canCreateBot(): boolean {
    return botsState.canCreate;
  }

  get botsLoading(): boolean {
    return botsState.loading;
  }

  get botsError(): string {
    return botsState.error;
  }

  get botActionBusy(): string {
    return botsState.actionBusy;
  }

  /** The recent wakes of a bot whose Settings panel has loaded. */
  botWakes(id: string): BotWakeRecord[] {
    return botsState.wakesFor(id);
  }

  botWakesLoading(id: string): boolean {
    return botsState.wakesLoading(id);
  }

  botWakesError(id: string): string {
    return botsState.wakesError(id);
  }

  /** The checks of a bot whose Settings panel has loaded. */
  botChecks(id: string): BotCheck[] {
    return botsState.checksFor(id);
  }

  botChecksLoading(id: string): boolean {
    return botsState.checksLoadingFor(id);
  }

  botChecksError(id: string): string {
    return botsState.checksErrorFor(id);
  }

  /** The in-flight action of one check: `save`, `run`, `delete` or empty. */
  botCheckBusy(checkId: string): string {
    return botsState.checkBusyAction(checkId);
  }

  /** The server's sentence after a refused check action, empty otherwise. */
  botCheckActionError(checkId: string): string {
    return botsState.checkErrorFor(checkId);
  }

  /** The continuity payload of a Memory panel that has loaded. */
  botContinuity(id: string): BotContinuity | null {
    return botsState.continuity(id);
  }

  botContinuityLoading(id: string): boolean {
    return botsState.continuityIsLoading(id);
  }

  botContinuityError(id: string): string {
    return botsState.continuityErrorFor(id);
  }

  /** The server's plain sentence after a refused dream-hour save. */
  botDreamHourError(id: string): string {
    return botsState.dreamHourErrorFor(id);
  }

  canDreamBot(bot: BotRecord): boolean {
    return botsState.canDream(bot);
  }

  /** The bot that owns this conversation, or undefined for a chat. */
  botForConversation(conversationId: string | null | undefined): BotRecord | undefined {
    return botsState.botForConversation(conversationId);
  }

  /** The composed context behind an open Context panel. */
  botContextPreview(id: string): BotContextPreview | null {
    return botsState.contextPreview(id);
  }

  botContextPreviewLoading(id: string): boolean {
    return botsState.contextPreviewIsLoading(id);
  }

  botContextPreviewError(id: string): string {
    return botsState.contextPreviewErrorFor(id);
  }

  /** The owner's memory-proposal queue for one bot. */
  memoryProposals(id: string) {
    return botsState.memoryProposals(id);
  }

  memoryProposalsLoading(id: string): boolean {
    return botsState.memoryProposalsAreLoading(id);
  }

  memoryProposalsError(id: string): string {
    return botsState.memoryProposalsErrorFor(id);
  }

  memoryProposalStatus(id: string): 'pending' | 'applied' | 'rejected' | 'expired' {
    return botsState.memoryProposalStatus(id);
  }

  memoryProposalItemErrors(id: string): Record<string, string> {
    return botsState.memoryProposalItemErrorsFor(id);
  }

  async loadMemoryProposals(
    id: string,
    status: 'pending' | 'applied' | 'rejected' | 'expired' = 'pending'
  ): Promise<void> {
    return botsState.loadMemoryProposals(id, status);
  }

  async applyMemoryProposal(
    id: string,
    proposalId: string,
    confirmProtected = false
  ): Promise<boolean> {
    return botsState.applyMemoryProposal(id, proposalId, confirmProtected);
  }

  async rejectMemoryProposal(id: string, proposalId: string): Promise<boolean> {
    return botsState.rejectMemoryProposal(id, proposalId);
  }

  async bulkApplyMemoryProposals(
    id: string,
    proposalIds: string[],
    confirmProtected = false
  ): Promise<boolean> {
    return botsState.bulkApplyMemoryProposals(id, proposalIds, confirmProtected);
  }

  async bulkRejectMemoryProposals(id: string, proposalIds: string[]): Promise<boolean> {
    return botsState.bulkRejectMemoryProposals(id, proposalIds);
  }

  /** The server's sentence after a refused model-binding save. */
  botModelError(id: string): string {
    return botsState.modelErrorFor(id);
  }

  /** Wake pacing: the refusal sentence after a refused wake-ceiling save. */
  botWakeCapError(id: string): string {
    return botsState.wakeCapErrorFor(id);
  }

  /** Pinned projects, name-ordered, mixed into the Pinned section before chats. */
  get pinnedProjects(): Folder[] {
    return this.sortedProjects(true);
  }

  /** Unpinned projects for the Projects section. */
  get unpinnedProjects(): Folder[] {
    return this.sortedProjects(false);
  }

  private sortedProjects(pinned: boolean): Folder[] {
    return this.folders
      .filter(folder => folder.pinned === pinned)
      .sort((left, right) => left.name.localeCompare(right.name, undefined, { sensitivity: 'base' }));
  }

  /** One project's loaded chats, newest first, for the inline sidebar expansion. */
  projectChats(folderId: string): Conversation[] {
    return this.conversations
      .filter(item => item.folder_id === folderId && !item.archived)
      .sort((left, right) => right.updated_at_ms - left.updated_at_ms);
  }

  get draftFolder(): Folder | null {
    return this.draftFolderId ? this.folders.find(folder => folder.id === this.draftFolderId) ?? null : null;
  }

  get canStartChat(): boolean {
    return this.online && Boolean(this.selectedConnectionId) && Boolean(this.selectedModelId);
  }

  get currentConversation(): ConversationDetail['conversation'] | null {
    return this.conversationDetail?.conversation ?? null;
  }

  get currentFolder(): Folder | null {
    const folderId = this.currentConversation?.folder_id;
    if (!folderId) return null;
    return this.folders.find(folder => folder.id === folderId) ?? null;
  }

  get currentMemoryMode(): MemoryMode | null {
    return this.currentFolder?.memory_mode ?? null;
  }

  get inheritsGlobalMemory(): boolean {
    return this.currentMemoryMode === 'inherit_global';
  }

  get memoryCounts(): { total: number; active: number; superseded: number; pinned: number; global: number; project: number } {
    const items = this.memories;
    return {
      total: items.length,
      active: items.filter(item => item.status === 'active').length,
      superseded: items.filter(item => item.status === 'superseded').length,
      pinned: items.filter(item => item.pinned).length,
      global: items.filter(item => item.scope === 'global').length,
      project: items.filter(item => item.scope === 'project').length
    };
  }

  get memoryListCapped(): boolean {
    return this.memories.length >= memoryListLimit;
  }

  get memoryClearTargets(): Array<{ value: string; label: string }> {
    return [
      { value: 'global', label: 'Global memory' },
      ...this.folders.map(folder => ({ value: folder.id, label: `Project: ${folder.name}` }))
    ];
  }

  get memoryMaintenanceTargets(): Array<{ value: string; label: string }> {
    return [
      { value: 'global', label: 'Global memory' },
      ...this.folders.map(folder => ({ value: folder.id, label: `Project: ${folder.name}` }))
    ];
  }

  get memoryMaintenanceForTarget(): MemoryMaintenanceCounts | null {
    const target = this.memoryConsolidateTarget;
    return (
      this.memoryStatus?.maintenance?.find(entry =>
        target === 'global'
          ? entry.scope === 'global' && !entry.folder_id
          : entry.scope === 'project' && entry.folder_id === target
      ) ?? null
    );
  }

  get memoryHealthScopeLabel(): string {
    const health = this.memoryStatus?.health;
    return health?.scope === 'project'
      ? `Project memory · ${this.memoryFolderName(health.folder_id)}`
      : 'Global memory';
  }

  get modelDisplay(): string {
    return this.selectedModelId || 'Choose model';
  }

  /** Sign in and load the workspace behind the session. */
  async signIn(username: string, password: string): Promise<boolean> {
    this.authBusy = true;
    this.authError = null;
    try {
      this.session = await loginApi(username, password);
      this.authResolved = true;
      // A forced change comes first: the content routes stay closed until
      // the password is changed.
      if (!this.session.account.must_change_password) {
        router.navigate('/chat');
        await this.loadWorkspace();
      }
      return true;
    } catch (cause) {
      this.authError = this.authFailure(cause);
      return false;
    } finally {
      this.authBusy = false;
    }
  }

  /** Change the password. The server rotates the session with it. */
  async changePassword(currentPassword: string, newPassword: string): Promise<boolean> {
    this.authBusy = true;
    this.authError = null;
    try {
      this.session = await changePasswordApi(currentPassword, newPassword);
      this.authResolved = true;
      router.navigate('/chat');
      await this.loadWorkspace();
      return true;
    } catch (cause) {
      this.authError = this.authFailure(cause);
      return false;
    } finally {
      this.authBusy = false;
    }
  }

  /** Sign out, drop the session and return to the login screen. */
  async signOut() {
    this.authBusy = true;
    try {
      await logoutApi();
    } catch {
      // The local session is dropped either way.
    }
    this.session = null;
    this.authError = null;
    this.teardownWorkspace();
    this.authBusy = false;
    router.navigate('/login');
  }

  /** Whether the failure means "there is no session". */
  private isUnauthenticated(cause: unknown): boolean {
    return this.authCode(cause) === 'unauthenticated';
  }

  /** The auth failure as the login screens render it. */
  private authFailure(cause: unknown): AuthFailure {
    const failure = cause as Partial<AuthFailure> | null;
    if (failure && typeof failure.code === 'string' && typeof failure.message === 'string') {
      return {
        code: failure.code,
        message: failure.message,
        retryAfterMs: typeof failure.retryAfterMs === 'number' ? failure.retryAfterMs : null
      };
    }
    return { code: 'request_failed', message: this.message(cause), retryAfterMs: null };
  }

  private authCode(cause: unknown): string {
    const failure = cause as { code?: unknown } | null;
    return failure && typeof failure.code === 'string' ? failure.code : '';
  }

  async start() {
    if (this.started) return;
    this.started = true;
    theme.init();
    router.init();
    petState.init();
    document.addEventListener('click', this.onDocumentClick);
    document.addEventListener('keydown', this.onGlobalKeydown);
    window.addEventListener('online', this.onBrowserOnline);
    window.addEventListener('offline', this.onBrowserOffline);
    this.defaultModel = this.readStorage('eggui.defaultModel') ?? '';
    try {
      const storedFavorites = this.readStorage('eggui.favoriteModels');
      this.favoriteModels = storedFavorites ? JSON.parse(storedFavorites) as string[] : [];
    } catch {
      this.favoriteModels = [];
    }
    if (typeof navigator !== 'undefined' && !navigator.onLine) this.onBrowserOffline();
    // The boot guard. The session resolves before any content is
    // loaded, so a signed-out client never reaches the workspace.
    try {
      this.session = await fetchSession();
    } catch (cause) {
      this.authResolved = true;
      if (!this.isUnauthenticated(cause)) {
        this.bootError = this.message(cause);
        this.booting = false;
        return;
      }
      this.session = null;
      this.booting = false;
      return;
    }
    this.authResolved = true;
    await this.connectAndLoad();
  }

  /** Load the workspace content. The session is already resolved. */
  async loadWorkspace() {
    await this.connectAndLoad();
  }

  async retryConnection(): Promise<void> {
    if (this.retryPromise) return this.retryPromise;
    if (typeof navigator !== 'undefined' && !navigator.onLine) {
      this.onBrowserOffline();
      return;
    }
    this.retrying = true;
    this.retryPromise = (async () => {
      if (!this.session) {
        // A retry after a failed boot still resolves the session before
        // loading any workspace content.
        try {
          this.session = await fetchSession();
          this.authResolved = true;
        } catch (cause) {
          this.authResolved = true;
          if (!this.isUnauthenticated(cause)) {
            this.bootError = this.message(cause);
            this.offlineReason = typeof navigator !== 'undefined' && !navigator.onLine
              ? 'browser-offline'
              : 'server-unavailable';
          } else {
            this.session = null;
          }
          this.booting = false;
          return;
        }
      }
      await this.connectAndLoad();
    })().finally(() => {
      this.retrying = false;
      this.retryPromise = null;
    });
    return this.retryPromise;
  }

  private async connectAndLoad(): Promise<void> {
    try {
      await health();
      this.online = true;
      this.offlineReason = '';
      this.bootError = '';
      if (!this.bootLoaded) {
        if (!this.generationPollTimer) {
          this.generationPollTimer = setInterval(() => {
            if (this.conversations.some(item => item.generating)) void this.loadConversationList();
          }, 3_000);
        }
        void scheduledState.loadNotifications();
        this.workspaceSubscription ??= subscribeToWorkspaceEvents(scope => {
          scheduledState.onWorkspaceChanged(scope);
          botsState.onWorkspaceChanged(scope);
          petState.notifyWorkspaceChanged();
        });
        await Promise.all([
          this.loadConnections(),
          this.loadConversationList(),
          this.loadFolders(),
          this.loadPlugins(),
          botsState.load(),
          eggsearchStatus().then(status => this.applyEggsearchStatus(status)).catch(() => {
            this.eggsearchEnabled = false;
            this.eggsearchConfigured = false;
            this.eggsearchMessage = 'Web search status could not be checked.';
          }),
          appSettings().then(settings => this.applyAppSettings(settings)).catch(() => {})
        ]);
        this.bootLoaded = true;
      }
    } catch (cause) {
      this.online = false;
      this.offlineReason = typeof navigator !== 'undefined' && !navigator.onLine
        ? 'browser-offline'
        : 'server-unavailable';
      this.bootError = this.bootLoaded ? '' : this.message(cause);
    } finally {
      this.booting = false;
    }
  }

  applyAppSettings(settings: AppSettings) {
    this.webSearchEnabled = settings.web_search_enabled;
    this.webSearchDegradedFallback = settings.web_search_degraded_fallback ?? true;
    const coding = settings.coding;
    if (coding) {
      this.codingEnabled = coding.enabled;
      this.codingRuntime = coding.runtime;
      const image = coding.coding_image;
      this.codingImage = image
        ? {
            reference: boundedTextSetting(image.reference, '', 500) || null,
            digest: boundedTextSetting(image.digest, '', 200) || null,
            size_bytes: typeof image.size_bytes === 'number' && Number.isFinite(image.size_bytes) && image.size_bytes > 0
              ? Math.floor(image.size_bytes)
              : 0,
            pinned: image.pinned === true
          }
        : null;
    }
    // The server returns the workspace limits at the top level and inside `coding`.
    const workspaceSetting = (key: keyof CodingWorkspaceSettings) => settings[key] ?? coding?.[key];
    this.codingWorkspaceTtlDays = boundedSetting(workspaceSetting('coding_workspace_ttl_days'), 0, 3650, 0);
    this.codingMaxWorkspaces = boundedSetting(workspaceSetting('coding_max_workspaces'), 1, 32, 8);
    this.codingMaxRunningWorkspaces = boundedSetting(workspaceSetting('coding_max_running_workspaces'), 1, 4, 2);
    this.codingIdleStopMinutes = boundedSetting(workspaceSetting('coding_idle_stop_minutes'), 0, 240, 15);
    this.codingWorkspaceCpus = boundedSetting(workspaceSetting('coding_workspace_cpus'), 1, 16, 2);
    this.codingWorkspaceMemoryMb = boundedMultipleOf256(workspaceSetting('coding_workspace_memory_mb'), 1024, 65536, 4096);
    this.codingWorkspaceHomeMb = boundedMultipleOf256(workspaceSetting('coding_workspace_home_mb'), 512, 65536, 2048);
    // The server returns the coding delegation settings at the top level and inside `coding`.
    const delegationSetting = (key: keyof CodingDelegationSettings) => settings[key] ?? coding?.[key];
    this.codingModel = boundedTextSetting(delegationSetting('coding_model'), '', 300);
    const agent = boundedTextSetting(delegationSetting('coding_agent'), 'build', 64);
    this.codingAgent = agent || 'build';
    const network = delegationSetting('coding_network_mode');
    this.codingNetworkMode = network === 'proxy' || network === 'offline' ? network : 'allow';
    this.codingProxyUrl = boundedTextSetting(delegationSetting('coding_proxy_url'), '', 2_000);
    this.codingTurnTimeoutSeconds = boundedSetting(
      delegationSetting('coding_turn_timeout_seconds'),
      60,
      3_600,
      1_800
    );
    this.codingMaxCallsPerRun = boundedSetting(delegationSetting('coding_max_calls_per_run'), 1, 5, 3);
    this.webSearchMaxTier = settings.web_search_max_tier === 'standard' ? 'standard' : defaultWebSearchMaxTier;
    this.webSearchStandardDeadline = boundedInteger(
      settings.web_search_standard_deadline_seconds,
      60,
      600,
      defaultWebSearchStandardDeadline
    );
    this.webSearchThoroughDeadline = boundedInteger(
      settings.web_search_thorough_deadline_seconds,
      300,
      1200,
      defaultWebSearchThoroughDeadline
    );
    this.deepResearchDeadlineMinutes = Math.round(
      boundedInteger(settings.deep_research_deadline_seconds, 600, 3600, 1200) / 60
    );
    this.webSearchResolverDomains = typeof settings.web_search_resolver_domains === 'string'
      ? settings.web_search_resolver_domains.trim()
      : '';
    this.webSearchSubagentEnabled = settings.web_search_subagent_enabled ?? true;
    this.webSearchSubagentModel = typeof settings.web_search_subagent_model === 'string'
      ? Array.from(settings.web_search_subagent_model.trim()).slice(0, maxWebSearchSubagentModelChars).join('')
      : '';
    this.webSearchSubagentMaxGlobal = boundedInteger(
      settings.web_search_subagent_max_global,
      1,
      20,
      defaultWebSearchSubagentMaxGlobal
    );
    this.webSearchSubagentMaxPerRun = boundedInteger(
      settings.web_search_subagent_max_per_run,
      1,
      5,
      defaultWebSearchSubagentMaxPerRun
    );
    this.memoryEnabled = settings.memory_enabled ?? true;
    this.memoryAutoCapture = settings.memory_auto_capture ?? true;
    this.memorySensitiveAutoCapture = settings.memory_sensitive_auto_capture ?? false;
    this.scheduledTasksEnabled = settings.scheduled_tasks_enabled ?? true;
    this.scheduledTaskModelCreation = settings.scheduled_task_model_creation ?? true;
    this.taskNotificationsEnabled = settings.task_notifications_enabled ?? true;
    this.taskTimezone = typeof settings.timezone === 'string' ? settings.timezone : '';
    this.spaceRefreshEnabled = settings.space_refresh_enabled ?? false;
    this.attachmentToolsEnabled = settings.attachment_tools_enabled ?? true;
    this.imageGenerationEnabled = settings.image_generation_enabled ?? false;
    this.imageGenerationConnectionId = boundedTextSetting(settings.image_generation_connection_id, '', 128);
    this.imageGenerationModel = boundedTextSetting(settings.image_generation_model, '', 300);
    this.ttsConnectionId = boundedTextSetting(settings.tts_connection_id, '', 128);
    this.ttsModel = boundedTextSetting(settings.tts_model, '', 300);
    this.ttsVoice = boundedTextSetting(settings.tts_voice, '', 128);
    this.browserEnabled = settings.browser_enabled ?? false;
    this.browserHeaded = settings.browser_headed ?? false;
    this.browserAttachLive = settings.browser_attach_live ?? false;
    this.browserAllowedHosts = Array.isArray(settings.browser_allowed_hosts)
      ? settings.browser_allowed_hosts.filter(host => typeof host === 'string' && host.trim() !== '')
      : [];
    this.browserInstalled = typeof settings.browser_installed === 'string' && settings.browser_installed
      ? settings.browser_installed
      : null;
    this.browserBusy = settings.browser_busy === true;
    const capabilities = settings.attachment_capabilities;
    this.attachmentCapabilities = capabilities && typeof capabilities === 'object' && !Array.isArray(capabilities)
      ? Object.fromEntries(Object.entries(capabilities).filter(([, value]) => value === 'images_allowed' || value === 'images_blocked'))
      : {};
  }

  applyMemoryStatus(status: MemoryStatusOverview) {
    this.memoryStatus = { ...status, maintenance: status.maintenance ?? [] };
    this.memoryEnabled = status.memory_enabled;
    this.memoryAutoCapture = status.auto_capture;
    this.memorySensitiveAutoCapture = status.sensitive_auto_capture;
  }

  async setWebSearchEnabled(event: Event) {
    const enabled = (event.currentTarget as HTMLInputElement).checked;
    this.webSearchSettingBusy = true;
    try {
      this.applyAppSettings(await updateAppSettings({ web_search_enabled: enabled }));
      toasts.success(enabled ? 'Web search enabled for chats.' : 'Web search disabled for chats.');
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.webSearchSettingBusy = false;
    }
  }

  async setWebSearchRecoverySetting(
    key: 'web_search_degraded_fallback',
    event: Event
  ) {
    const enabled = (event.currentTarget as HTMLInputElement).checked;
    this.webSearchRecoveryBusy = key;
    try {
      this.applyAppSettings(await updateAppSettings({ web_search_degraded_fallback: enabled }));
      toasts.success(`Weak evidence fallback ${enabled ? 'enabled' : 'disabled'}.`);
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.webSearchRecoveryBusy = '';
    }
  }

  async setBrowserEnabled(event: Event) {
    await this.patchBrowserSetting(
      { browser_enabled: (event.currentTarget as HTMLInputElement).checked },
      enabled => (enabled ? 'Browser tools enabled for chats.' : 'Browser tools disabled for chats.')
    );
  }

  async setBrowserHeaded(event: Event) {
    await this.patchBrowserSetting(
      { browser_headed: (event.currentTarget as HTMLInputElement).checked },
      enabled => (enabled ? 'The browser opens a visible window.' : 'The browser runs headless.')
    );
  }

  async setBrowserAttachLive(event: Event) {
    await this.patchBrowserSetting(
      { browser_attach_live: (event.currentTarget as HTMLInputElement).checked },
      enabled => (enabled ? 'A running dedicated-profile browser is reused.' : 'Every run launches a fresh browser.')
    );
  }

  async setBrowserAllowedHosts(hosts: string[]) {
    this.browserSettingBusy = true;
    try {
      this.applyAppSettings(await updateAppSettings({ browser_allowed_hosts: hosts }));
      toasts.success('Browser allowlist saved.');
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.browserSettingBusy = false;
    }
  }

  async resetBrowserProfile() {
    this.browserResetBusy = true;
    try {
      const result = await resetBrowserProfileApi();
      toasts.success(result.reset ? 'Browser profile removed.' : 'There was no browser profile to remove.');
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.browserResetBusy = false;
    }
  }

  private async patchBrowserSetting(
    patch: { browser_enabled?: boolean; browser_headed?: boolean; browser_attach_live?: boolean },
    message: (value: boolean) => string
  ) {
    this.browserSettingBusy = true;
    try {
      this.applyAppSettings(await updateAppSettings(patch));
      const value = Object.values(patch)[0];
      toasts.success(message(value === true));
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.browserSettingBusy = false;
    }
  }

  async setAttachmentToolsEnabled(event: Event) {
    const enabled = (event.currentTarget as HTMLInputElement).checked;
    this.attachmentToolsBusy = true;
    try {
      this.applyAppSettings(await updateAppSettings({ attachment_tools_enabled: enabled }));
      toasts.success(enabled ? 'File tools enabled for chats.' : 'File tools disabled for chats.');
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.attachmentToolsBusy = false;
    }
  }

  async setImageGenerationEnabled(event: Event) {
    const enabled = (event.currentTarget as HTMLInputElement).checked;
    this.imageGenerationBusy = true;
    try {
      this.applyAppSettings(await updateAppSettings({ image_generation_enabled: enabled }));
      toasts.success(enabled ? 'Image generation enabled.' : 'Image generation turned off.');
      return true;
    } catch (cause) {
      this.fail(cause);
      return false;
    } finally {
      this.imageGenerationBusy = false;
    }
  }

  async setImageGenerationConnection(connectionId: string) {
    const id = Array.from(connectionId.trim()).slice(0, 128).join('');
    this.imageGenerationBusy = true;
    try {
      this.applyAppSettings(await updateAppSettings({ image_generation_connection_id: id }));
      toasts.success(id ? 'Image-generation connection saved.' : 'Image-generation connection cleared.');
      return true;
    } catch (cause) {
      this.fail(cause);
      return false;
    } finally {
      this.imageGenerationBusy = false;
    }
  }

  async setImageGenerationModel(model: string) {
    const trimmed = Array.from(model.trim()).slice(0, 300).join('');
    this.imageGenerationBusy = true;
    try {
      this.applyAppSettings(await updateAppSettings({ image_generation_model: trimmed }));
      toasts.success(trimmed ? 'Image-generation model saved.' : 'Image-generation model cleared.');
      return true;
    } catch (cause) {
      this.fail(cause);
      return false;
    } finally {
      this.imageGenerationBusy = false;
    }
  }

  async setTtsConnection(connectionId: string) {
    const id = Array.from(connectionId.trim()).slice(0, 128).join('');
    this.readAloudBusy = true;
    try {
      this.applyAppSettings(await updateAppSettings({ tts_connection_id: id }));
      toasts.success(id ? 'Read-aloud connection saved.' : 'Read-aloud connection cleared.');
      return true;
    } catch (cause) {
      this.fail(cause);
      return false;
    } finally {
      this.readAloudBusy = false;
    }
  }

  async setTtsModel(model: string) {
    const trimmed = Array.from(model.trim()).slice(0, 300).join('');
    this.readAloudBusy = true;
    try {
      this.applyAppSettings(await updateAppSettings({ tts_model: trimmed }));
      toasts.success(trimmed ? 'Read-aloud model saved.' : 'Read-aloud model cleared.');
      return true;
    } catch (cause) {
      this.fail(cause);
      return false;
    } finally {
      this.readAloudBusy = false;
    }
  }

  async setTtsVoice(voice: string) {
    const trimmed = Array.from(voice.trim()).slice(0, 128).join('');
    this.readAloudBusy = true;
    try {
      this.applyAppSettings(await updateAppSettings({ tts_voice: trimmed }));
      toasts.success(trimmed ? 'Read-aloud voice saved.' : 'Read-aloud voice cleared.');
      return true;
    } catch (cause) {
      this.fail(cause);
      return false;
    } finally {
      this.readAloudBusy = false;
    }
  }

  async updateScheduledSettings(
    patch: {
      scheduled_tasks_enabled?: boolean;
      scheduled_task_model_creation?: boolean;
      task_notifications_enabled?: boolean;
      space_refresh_enabled?: boolean;
      timezone?: string | null;
    },
    message: string
  ) {
    this.scheduledSettingsBusy = Object.keys(patch)[0] ?? '';
    try {
      this.applyAppSettings(await updateAppSettings(patch));
      if (message) toasts.success(message);
      return true;
    } catch (cause) {
      this.fail(cause);
      return false;
    } finally {
      this.scheduledSettingsBusy = '';
    }
  }

  async setCodingEnabled(enabled: boolean) {
    this.codingBusy = 'coding_enabled';
    try {
      this.applyAppSettings(await updateAppSettings({ coding_enabled: enabled }));
      toasts.success(enabled ? 'Coding enabled.' : 'Coding turned off.');
      return true;
    } catch (cause) {
      this.fail(cause);
      return false;
    } finally {
      this.codingBusy = '';
    }
  }

  async refreshCodingRuntime() {
    try {
      this.codingRuntime = await fetchCodingRuntime();
    } catch {
      // A status refresh never blocks the settings page.
    }
  }

  async setupCodingRuntime() {
    this.codingBusy = 'setup';
    this.codingError = '';
    try {
      this.codingRuntime = await codingRuntimeSetup();
      // Install and verification run in the background; poll until it settles.
      for (let attempt = 0; attempt < 120; attempt += 1) {
        const state = this.codingRuntime?.setup_state;
        if (state !== 'updating' && state !== 'verifying') break;
        await new Promise(resolve => setTimeout(resolve, 1500));
        this.codingRuntime = await fetchCodingRuntime();
      }
      if (this.codingRuntime?.setup_state === 'ready') {
        toasts.success('Coding runtime ready.');
      } else if (this.codingRuntime?.last_error) {
        this.codingError = this.codingRuntime.last_error;
      }
      return this.codingRuntime?.setup_state === 'ready';
    } catch (cause) {
      this.codingError = this.message(cause);
      this.fail(cause);
      return false;
    } finally {
      this.codingBusy = '';
    }
  }

  async rollbackCodingRuntime(version: string) {
    this.codingBusy = 'rollback';
    this.codingError = '';
    try {
      this.codingRuntime = await codingRuntimeRollback(version);
      toasts.success(`Using coding runtime ${version}.`);
      return true;
    } catch (cause) {
      this.codingError = this.message(cause);
      this.fail(cause);
      return false;
    } finally {
      this.codingBusy = '';
    }
  }

  /** Open the workspace manager from the profile menu or Settings. */
  openCodingWorkspaceManager(trigger: HTMLElement | null = null) {
    this.codingWorkspaceManagerTrigger = trigger;
    this.codingWorkspaceManagerOpen = true;
  }

  /** Open the manager focused on one workspace, from a coding tool result. */
  openCodingWorkspace(workspaceId: string, trigger: HTMLElement | null = null) {
    this.codingWorkspaceFocusId = workspaceId.trim();
    this.openCodingWorkspaceManager(trigger);
  }

  closeCodingWorkspaceManager() {
    this.codingWorkspaceManagerOpen = false;
    this.codingWorkspaceFocusId = '';
    const target = this.codingWorkspaceManagerTrigger;
    this.codingWorkspaceManagerTrigger = null;
    if (!target) return;
    const focus = () => {
      if (target.isConnected) target.focus();
    };
    if (typeof requestAnimationFrame === 'function') requestAnimationFrame(focus);
    else setTimeout(focus, 0);
  }

  /** Load the list and the storage summary together; both are cheap local reads. */
  async loadCodingWorkspaces(includeDeleted = this.codingWorkspacesIncludeDeleted) {
    this.codingWorkspacesIncludeDeleted = includeDeleted;
    this.codingWorkspacesLoading = true;
    this.codingWorkspacesError = '';
    try {
      const [list, storage] = await Promise.all([
        fetchCodingWorkspaces(includeDeleted),
        fetchCodingWorkspaceStorage().catch(() => null)
      ]);
      this.codingWorkspaces = list.workspaces ?? [];
      if (storage) this.codingWorkspaceStorage = storage;
      this.codingWorkspacesLoaded = true;
    } catch (cause) {
      this.codingWorkspacesError = codingWorkspaceErrorMessage(cause);
    } finally {
      this.codingWorkspacesLoading = false;
    }
  }

  /** Refresh only the summary, for the profile-menu badge; failures keep the last value. */
  async refreshCodingWorkspaceStorage() {
    try {
      this.codingWorkspaceStorage = await fetchCodingWorkspaceStorage();
    } catch {
      // The manager shows its own error when it opens.
    }
  }

  async createCodingWorkspace(title?: string): Promise<CodingWorkspace | null> {
    this.codingWorkspaceBusy = 'create';
    this.codingWorkspacesError = '';
    try {
      const value = title?.trim().slice(0, 120) ?? '';
      const created = await createCodingWorkspaceApi(value ? { title: value } : {});
      await this.loadCodingWorkspaces();
      toasts.success(`Workspace “${created.title}” created.`);
      return created;
    } catch (cause) {
      this.codingWorkspacesError = codingWorkspaceErrorMessage(cause);
      return null;
    } finally {
      this.codingWorkspaceBusy = '';
    }
  }

  async startCodingWorkspace(id: string): Promise<boolean> {
    return this.runCodingWorkspaceAction(`start:${id}`, id, async () => {
      this.replaceCodingWorkspace(await startCodingWorkspaceApi(id));
      toasts.success('Workspace started.');
    });
  }

  async stopCodingWorkspace(id: string): Promise<boolean> {
    return this.runCodingWorkspaceAction(`stop:${id}`, id, async () => {
      this.replaceCodingWorkspace(await stopCodingWorkspaceApi(id));
      toasts.success('Workspace stopped.');
    });
  }

  async deleteCodingWorkspace(id: string): Promise<boolean> {
    return this.runCodingWorkspaceAction(`delete:${id}`, id, async () => {
      await deleteCodingWorkspaceApi(id);
      toasts.success('Workspace deleted.');
    });
  }

  async measureCodingWorkspace(id: string): Promise<boolean> {
    return this.runCodingWorkspaceAction(`measure:${id}`, id, async () => {
      this.replaceCodingWorkspace(await measureCodingWorkspaceApi(id));
      await this.refreshCodingWorkspaceStorage();
    });
  }

  async probeCodingWorkspace(id: string): Promise<boolean> {
    this.codingWorkspaceBusy = `probe:${id}`;
    this.codingWorkspacesError = '';
    try {
      const report = await probeCodingWorkspaceApi(id);
      // The route returns the refreshed workspace row plus the probe result.
      this.replaceCodingWorkspace(report);
      const ok = report.probe?.ok === true;
      if (ok) {
        toasts.success('Workspace probe passed: the VM mounted its workspace and wrote a file.');
      } else {
        toasts.error('The workspace probe failed: the VM did not write and read its probe file.');
      }
      return ok;
    } catch (cause) {
      this.codingWorkspacesError = codingWorkspaceErrorMessage(cause);
      return false;
    } finally {
      this.codingWorkspaceBusy = '';
    }
  }

  async loadCodingWorkspaceFiles(id: string, path = ''): Promise<CodingWorkspaceFiles | null> {
    this.codingWorkspaceFilesBusy = true;
    this.codingWorkspaceFilesError = '';
    try {
      const files = await fetchCodingWorkspaceFiles(id, path);
      this.codingWorkspaceFiles = files;
      this.codingWorkspaceFilesPath = path;
      return files;
    } catch (cause) {
      this.codingWorkspaceFilesError = codingWorkspaceErrorMessage(cause);
      return null;
    } finally {
      this.codingWorkspaceFilesBusy = false;
    }
  }

  resetCodingWorkspaceFiles() {
    this.codingWorkspaceFiles = null;
    this.codingWorkspaceFilesPath = '';
    this.codingWorkspaceFilesError = '';
  }

  async deleteCodingWorkspaceFiles(id: string, paths: string[]): Promise<CodingWorkspaceFilesDeleteResult | null> {
    if (!paths.length) return { deleted: [], failed: [] };
    this.codingWorkspaceBusy = `files:${id}`;
    this.codingWorkspaceFilesError = '';
    try {
      const result = await deleteCodingWorkspaceFilesApi(id, paths);
      const failed = result.failed ?? [];
      const deleted = result.deleted ?? [];
      if (failed.length) {
        // The server re-validates every path; surface each rejection by relative path.
        this.codingWorkspaceFilesError = failed.map(item => `${item.path} (${item.code})`).join(' · ');
        toasts.error(failed.length === 1 ? 'One path could not be deleted.' : `${failed.length} paths could not be deleted.`);
      } else {
        toasts.success(deleted.length === 1 ? 'Deleted.' : `${deleted.length} paths deleted.`);
      }
      if (deleted.length) await this.refreshCodingWorkspaceStorage();
      return { deleted, failed };
    } catch (cause) {
      this.codingWorkspaceFilesError = codingWorkspaceErrorMessage(cause);
      return null;
    } finally {
      this.codingWorkspaceBusy = '';
    }
  }

  async updateCodingWorkspaceSettings(patch: CodingWorkspaceSettings, message = ''): Promise<boolean> {
    if (!Object.keys(patch).length) return true;
    this.codingWorkspaceSettingsBusy = Object.keys(patch)[0] ?? '';
    try {
      this.applyAppSettings(await updateAppSettings(patch));
      if (message) toasts.success(message);
      return true;
    } catch (cause) {
      this.fail(cause);
      return false;
    } finally {
      this.codingWorkspaceSettingsBusy = '';
    }
  }

  async updateCodingDelegationSettings(patch: CodingDelegationSettings, message = ''): Promise<boolean> {
    if (!Object.keys(patch).length) return true;
    this.codingDelegationSettingsBusy = Object.keys(patch)[0] ?? '';
    try {
      this.applyAppSettings(await updateAppSettings(patch));
      if (message) toasts.success(message);
      return true;
    } catch (cause) {
      this.fail(cause);
      return false;
    } finally {
      this.codingDelegationSettingsBusy = '';
    }
  }

  private async runCodingWorkspaceAction(key: string, id: string, action: () => Promise<void>): Promise<boolean> {
    this.codingWorkspaceBusy = key;
    this.codingWorkspacesError = '';
    try {
      await action();
      await this.loadCodingWorkspaces();
      return true;
    } catch (cause) {
      // Refresh first so a failed start/stop still shows the server's honest state.
      await this.loadCodingWorkspaces();
      this.codingWorkspacesError = codingWorkspaceErrorMessage(cause);
      return false;
    } finally {
      this.codingWorkspaceBusy = '';
    }
  }

  private replaceCodingWorkspace(workspace: CodingWorkspace) {
    this.codingWorkspaces = this.codingWorkspaces.some(item => item.id === workspace.id)
      ? this.codingWorkspaces.map(item => (item.id === workspace.id ? workspace : item))
      : [...this.codingWorkspaces, workspace];
  }

  async useBrowserTimezone() {
    const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
    if (!zone) {
      toasts.warning('This browser did not report a timezone.');
      return;
    }
    await this.updateScheduledSettings({ timezone: zone }, `Tasks now use ${zone}.`);
  }

  async setWebSearchMaxTier(value: WebSearchTier) {
    if (value !== 'standard' && value !== 'thorough') {
      toasts.warning('Choose Standard only or Thorough allowed.');
      return;
    }
    this.webSearchAdvancedBusy = true;
    try {
      this.applyAppSettings(await updateAppSettings({ web_search_max_tier: value }));
      toasts.success(value === 'thorough'
        ? 'Regular chat search may extend to Thorough.'
        : 'Regular chat search is capped at Standard.');
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.webSearchAdvancedBusy = false;
    }
  }

  async setWebSearchDeadlines(standard: number, thorough: number) {
    if (!Number.isInteger(standard) || standard < 60 || standard > 600) {
      toasts.warning('Standard search deadline must be a whole number from 60 to 600 seconds.');
      return;
    }
    if (!Number.isInteger(thorough) || thorough < 300 || thorough > 1200) {
      toasts.warning('Thorough search deadline must be a whole number from 300 to 1200 seconds.');
      return;
    }
    this.webSearchAdvancedBusy = true;
    try {
      this.applyAppSettings(await updateAppSettings({
        web_search_standard_deadline_seconds: standard,
        web_search_thorough_deadline_seconds: thorough
      }));
      toasts.success('Search deadlines saved.');
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.webSearchAdvancedBusy = false;
    }
  }

  async setDeepResearchDeadline(minutes: number) {
    if (!Number.isInteger(minutes) || minutes < 10 || minutes > 60) {
      toasts.warning('Deep research deadline must be a whole number of minutes from 10 to 60.');
      return;
    }
    this.deepResearchDeadlineBusy = true;
    try {
      this.applyAppSettings(await updateAppSettings({
        deep_research_deadline_seconds: minutes * 60
      }));
      toasts.success('Deep research deadline saved.');
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.deepResearchDeadlineBusy = false;
    }
  }

  async setWebSearchResolverDomains(value: string) {
    const trimmed = value.trim();
    this.webSearchAdvancedBusy = true;
    try {
      this.applyAppSettings(await updateAppSettings({ web_search_resolver_domains: trimmed }));
      toasts.success(trimmed
        ? 'Extra resolver domains saved.'
        : 'Resolver domains reset to the curated allowlist.');
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.webSearchAdvancedBusy = false;
    }
  }

  async setWebSearchSubagentEnabled(enabled: boolean) {
    this.webSearchSubagentBusy = true;
    try {
      this.applyAppSettings(await updateAppSettings({ web_search_subagent_enabled: enabled }));
      toasts.success(enabled
        ? 'Search subagent enabled. Complex searches may use a bounded retrieval worker.'
        : 'Search subagent disabled. Regular search uses direct searches only.');
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.webSearchSubagentBusy = false;
    }
  }

  async setWebSearchSubagentModel(model: string) {
    const trimmed = Array.from(model.trim()).slice(0, maxWebSearchSubagentModelChars).join('');
    this.webSearchSubagentBusy = true;
    try {
      this.applyAppSettings(await updateAppSettings({ web_search_subagent_model: trimmed }));
      toasts.success(trimmed
        ? 'Subagent model saved.'
        : 'Search subagent will use this chat’s model.');
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.webSearchSubagentBusy = false;
    }
  }

  async setWebSearchConcurrency(global: number, perRun: number) {
    if (!Number.isInteger(global) || global < 1 || global > 20) {
      toasts.warning('Global search workers must be a whole number from 1 to 20.');
      return;
    }
    if (!Number.isInteger(perRun) || perRun < 1 || perRun > 5) {
      toasts.warning('Search workers per run must be a whole number from 1 to 5.');
      return;
    }
    this.webSearchSubagentBusy = true;
    try {
      this.applyAppSettings(await updateAppSettings({
        web_search_subagent_max_global: global,
        web_search_subagent_max_per_run: perRun
      }));
      toasts.success(`Search concurrency saved: up to ${this.webSearchSubagentMaxGlobal} global and ${this.webSearchSubagentMaxPerRun} per run.`);
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.webSearchSubagentBusy = false;
    }
  }

  async setMemoryEnabled(event: Event) {
    const enabled = (event.currentTarget as HTMLInputElement).checked;
    this.memorySettingBusy = true;
    try {
      this.applyAppSettings(await updateAppSettings({ memory_enabled: enabled }));
      toasts.success(enabled ? 'Memory resumed.' : 'Memory paused. No memories will be retrieved or added.');
      void this.loadMemoryStatus();
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.memorySettingBusy = false;
    }
  }

  async setMemoryAutoCapture(event: Event) {
    const enabled = (event.currentTarget as HTMLInputElement).checked;
    this.memoryAutoCaptureBusy = true;
    try {
      this.applyAppSettings(await updateAppSettings({ memory_auto_capture: enabled }));
      toasts.success(enabled
        ? 'Automatic capture enabled. New chats may add memories after they go idle.'
        : 'Automatic capture disabled. No new memories will be learned from chats.');
      void this.loadMemoryStatus();
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.memoryAutoCaptureBusy = false;
    }
  }

  async setMemorySensitiveAutoCapture(event: Event) {
    const enabled = (event.currentTarget as HTMLInputElement).checked;
    this.memorySensitiveAutoCaptureBusy = true;
    try {
      this.applyAppSettings(await updateAppSettings({ memory_sensitive_auto_capture: enabled }));
      toasts.success(enabled
        ? 'Sensitive-topic automatic capture enabled.'
        : 'Sensitive-topic automatic capture disabled.');
      void this.loadMemoryStatus();
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.memorySensitiveAutoCaptureBusy = false;
    }
  }

  async setAttachmentCapability(key: string, value: AttachmentCapabilityValue | null) {
    if (!key.includes(':')) {
      toasts.warning('Use connection_id:model_id for an image capability override.');
      return;
    }
    const next = { ...this.attachmentCapabilities };
    if (value) next[key] = value;
    else delete next[key];
    try {
      this.applyAppSettings(await updateAppSettings({ attachment_capabilities: next }));
      toasts.success(value === 'images_allowed'
        ? 'Images allowed for this model.'
        : value === 'images_blocked'
          ? 'Images blocked for this model.'
          : 'Image capability override removed.');
    } catch (cause) {
      this.fail(cause);
    }
  }

  async loadAttachmentStorage() {
    this.attachmentStorageBusy = true;
    try {
      this.attachmentStorage = await fetchAttachmentStorage();
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.attachmentStorageBusy = false;
    }
  }

  async removeUnusedAttachments() {
    this.attachmentStorageBusy = true;
    try {
      this.attachmentStorage = await runAttachmentGcApi();
      await this.validatePendingAttachments();
      toasts.success('Unreferenced attachments older than 24 hours were removed.');
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.attachmentStorageBusy = false;
    }
  }

  async selectMemoryConsolidateTarget(target: string) {
    this.memoryConsolidateTarget = target;
    await this.loadMemoryStatus();
  }

  async loadMemoryStatus() {
    const token = ++this.memoryStatusToken;
    const target = this.memoryConsolidateTarget;
    const statusTarget: MemoryStatusTarget = target === 'global'
      ? { scope: 'global' }
      : { scope: 'project', folder_id: target };
    this.memoryStatusLoading = true;
    this.memoryStatusError = '';
    try {
      const status = await fetchMemoryStatus(statusTarget);
      if (token === this.memoryStatusToken) this.applyMemoryStatus(status);
    } catch (cause) {
      if (token === this.memoryStatusToken) this.memoryStatusError = this.message(cause);
    } finally {
      if (token === this.memoryStatusToken) this.memoryStatusLoading = false;
    }
  }

  async refreshMemoryStatus() {
    await Promise.all([this.loadMemories(), this.loadMemoryStatus()]);
    if (this.memoryStatusError || this.memoryError) {
      toasts.error(this.memoryStatusError || this.memoryError);
    } else {
      toasts.success('Memory status refreshed.');
    }
  }

  async loadMemorySummaries() {
    const target = this.memoryConsolidateTarget;
    const scope: MemoryScope = target === 'global' ? 'global' : 'project';
    this.memorySummariesLoading = true;
    this.memorySummariesError = '';
    try {
      this.memorySummaries = await fetchMemorySummaries(scope, scope === 'project' ? target : undefined);
    } catch (cause) {
      this.memorySummariesError = this.message(cause);
      this.memorySummaries = null;
    } finally {
      this.memorySummariesLoading = false;
    }
  }

  async consolidateMemory() {
    if (this.memoryConsolidateBusy) return;
    if (!this.memoryEnabled) {
      toasts.error('Resume memory before consolidating.');
      return;
    }
    const target = this.memoryConsolidateTarget;
    const scope: MemoryScope = target === 'global' ? 'global' : 'project';
    const label = target === 'global'
      ? 'global memory'
      : `memory in “${this.memoryFolderName(target)}”`;
    const yes = await confirmDialog.ask({
      title: 'Consolidate duplicates?',
      message: `Archive near-duplicate ${label}? One row in each group stays active. The others are archived, not deleted: they remain in the library under Superseded and are labelled “Archived as duplicate”.`,
      confirmLabel: 'Consolidate duplicates'
    });
    if (!yes) return;
    this.memoryConsolidateBusy = true;
    try {
      const result = await consolidateMemoriesApi(scope, scope === 'project' ? target : undefined);
      toasts.success(
        result.state === 'queued'
          ? 'Consolidation queued. Duplicate rows are archived as they are found.'
          : `Consolidation is ${result.state}.`
      );
      void this.loadMemoryStatus();
      void this.loadMemories();
      void this.loadMemorySummaries();
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.memoryConsolidateBusy = false;
    }
  }

  async updateFolderMemoryMode(folderId: string, mode: MemoryMode) {
    const folder = this.folders.find(item => item.id === folderId);
    if (!folder || folder.memory_mode === mode) return;
    if (this.folderMemoryModeBusy) return;
    const previous = folder.memory_mode;
    this.folderMemoryModeBusy = folderId;
    this.folders = this.folders.map(item => item.id === folderId ? { ...item, memory_mode: mode } : item);
    try {
      const updated = await updateFolderApi(folderId, { memory_mode: mode });
      this.folders = this.folders.map(item => item.id === updated.id ? updated : item);
      await Promise.all([this.loadMemoryStatus(), this.loadMemories()]);
      toasts.success(`“${folder.name}” memory mode set to ${memoryModeLabels[updated.memory_mode]}. Existing memories were kept.`);
    } catch (cause) {
      this.folders = this.folders.map(item => item.id === folderId ? { ...item, memory_mode: previous } : item);
      this.fail(cause);
    } finally {
      this.folderMemoryModeBusy = '';
    }
  }

  projectMemoryCount(folderId: string): ProjectMemoryCount {
    return countProjectMemories(this.memories, folderId);
  }

  async openMemorySettings(folderId = '') {
    this.contextPanel = null;
    router.navigate('/settings/memory');
    await tick();
    const reveal = (attempts: number) => {
      const target = document.getElementById(folderId ? `memory-project-${folderId}` : 'memory-projects-heading');
      if (!target) {
        if (attempts < 10) requestAnimationFrame(() => reveal(attempts + 1));
        return;
      }
      target.scrollIntoView({ block: 'start' });
      target.focus();
    };
    requestAnimationFrame(() => reveal(0));
  }

  async loadMemories() {
    const token = ++this.memoryLoadToken;
    this.memoryLoading = true;
    this.memoryError = '';
    try {
      const query: MemoryListQuery = { limit: memoryListLimit };
      if (this.memoryQuery.trim()) query.q = this.memoryQuery.trim();
      if (this.memoryScopeFilter !== 'all') query.scope = this.memoryScopeFilter;
      if (this.memoryStatusFilter !== 'all') query.status = this.memoryStatusFilter;
      const items = await fetchMemories(query);
      if (token === this.memoryLoadToken) this.memories = items;
    } catch (cause) {
      if (token === this.memoryLoadToken) this.memoryError = this.message(cause);
    } finally {
      if (token === this.memoryLoadToken) this.memoryLoading = false;
    }
  }

  resetMemoryFilters() {
    this.memoryQuery = '';
    this.memoryScopeFilter = 'all';
    this.memoryStatusFilter = 'active';
    void this.loadMemories();
  }

  openMemoryEditor(item?: MemoryItem) {
    if (!this.memoryEnabled) {
      toasts.warning('Memory is paused. Resume memory in Settings before adding or editing.');
      return;
    }
    this.memoryDraft = item
      ? {
          id: item.id,
          scope: item.scope,
          folderId: item.folder_id ?? '',
          scopeLocked: true,
          kind: item.kind,
          title: item.title,
          content: item.content,
          retrievalKeys: item.retrieval_keys,
          confidence: item.confidence,
          importance: item.importance,
          sensitivity: item.sensitivity,
          pinned: item.pinned,
          entities: item.entities.join(', '),
          sensitiveConfirmed: false,
          origin: item.origin,
          userEdited: item.user_edited,
          sourceConversationId: item.source_conversation_id,
          sourceMessageId: item.source_message_id,
          sourceRunId: item.source_run_id,
          sourceLabel: item.source_label,
          sourceExcerpt: item.source_excerpt
        }
      : emptyMemoryDraft('global', '');
    this.memoryEditorError = '';
    this.memoryEditorSaving = false;
    this.memoryEditorOpen = true;
  }

  closeMemoryEditor() {
    this.memoryEditorOpen = false;
    this.memoryEditorError = '';
    this.memoryEditorSaving = false;
  }

  async createMemory(input: MemoryInput): Promise<MemoryItem> {
    const created = await createMemoryApi(input);
    this.memories = [created, ...this.memories.filter(item => item.id !== created.id)].slice(0, memoryListLimit);
    void this.loadMemoryStatus();
    return created;
  }

  async updateMemory(id: string, patch: MemoryPatch): Promise<MemoryItem> {
    const updated = await updateMemoryApi(id, patch);
    this.memories = this.memories.map(item => item.id === updated.id ? updated : item);
    void this.loadMemoryStatus();
    return updated;
  }

  /** Apply cold/warm/restore only after server success; a refusal leaves rows untouched. */
  async changeMemoryLifecycle(id: string, patch: MemoryPatch): Promise<boolean> {
    if (this.memoryLifecycleBusy[id]) return false;
    this.memoryLifecycleBusy = { ...this.memoryLifecycleBusy, [id]: true };
    this.memoryLifecycleError = { ...this.memoryLifecycleError, [id]: '' };
    try {
      await updateMemoryApi(id, patch);
      await Promise.all([this.loadMemories(), this.loadMemoryStatus()]);
      return true;
    } catch (cause) {
      this.memoryLifecycleError = { ...this.memoryLifecycleError, [id]: this.message(cause) };
      return false;
    } finally {
      this.memoryLifecycleBusy = { ...this.memoryLifecycleBusy, [id]: false };
    }
  }

  async saveMemory() {
    if (this.memoryEditorSaving) return;
    if (!this.memoryEnabled) {
      this.memoryEditorError = 'Memory is paused. Resume memory in Settings before saving.';
      return;
    }
    const draft = this.memoryDraft;
    const errors = memoryDraftErrorMessages(draft);
    if (errors.length) {
      this.memoryEditorError = errors.join(' ');
      return;
    }
    this.memoryEditorSaving = true;
    this.memoryEditorError = '';
    try {
      if (draft.id) {
        const patch: MemoryPatch = {
          kind: draft.kind,
          title: draft.title.trim(),
          content: draft.content.trim(),
          retrieval_keys: draft.retrievalKeys.trim(),
          confidence: draft.confidence,
          importance: draft.importance,
          sensitivity: draft.sensitivity,
          pinned: draft.pinned,
          entities: this.entityList(draft.entities)
        };
        await this.updateMemory(draft.id, patch);
        toasts.success('Memory updated.');
      } else {
        const input: MemoryInput = {
          scope: draft.scope,
          folder_id: draft.scope === 'project' ? draft.folderId : null,
          kind: draft.kind,
          title: draft.title.trim(),
          content: draft.content.trim(),
          retrieval_keys: draft.retrievalKeys.trim(),
          confidence: draft.confidence,
          importance: draft.importance,
          sensitivity: draft.sensitivity,
          pinned: draft.pinned,
          origin: draft.origin,
          entities: this.entityList(draft.entities),
          source_conversation_id: draft.sourceConversationId,
          source_message_id: draft.sourceMessageId,
          source_run_id: draft.sourceRunId,
          source_label: draft.sourceLabel,
          source_excerpt: draft.sourceExcerpt
        };
        await this.createMemory(input);
        toasts.success('Memory saved.');
      }
      this.memoryEditorOpen = false;
      await this.loadMemories();
    } catch (cause) {
      const message = this.message(cause);
      this.memoryEditorError = message.startsWith('Memory') ? message : `Memory was not saved. ${message}`;
    } finally {
      this.memoryEditorSaving = false;
    }
  }

  async toggleMemoryPinned(item: MemoryItem) {
    if (!this.memoryEnabled) {
      toasts.warning('Memory is paused. Resume memory in Settings before changing items.');
      return;
    }
    try {
      const updated = await this.updateMemory(item.id, { pinned: !item.pinned });
      toasts.success(updated.pinned ? 'Memory pinned.' : 'Memory unpinned.');
    } catch (cause) {
      this.fail(cause);
    }
  }

  async deleteMemory(id: string, title = 'this memory') {
    const yes = await confirmDialog.ask({
      title: 'Delete memory?',
      message: `“${title}” will be removed permanently. This cannot be undone.`,
      confirmLabel: 'Delete memory',
      danger: true
    });
    if (!yes) return;
    try {
      await deleteMemoryApi(id);
      this.memories = this.memories.filter(item => item.id !== id);
      void this.loadMemoryStatus();
      toasts.success('Memory deleted.');
    } catch (cause) {
      this.fail(cause);
    }
  }

  async clearMemories(scope: MemoryScope, folderId?: string) {
    if (scope === 'project' && !folderId) {
      toasts.error('Choose a project before clearing project memory.');
      return;
    }
    if (this.memoryClearBusy) return;
    const label = scope === 'global' ? 'global memory' : `memory in “${this.memoryFolderName(folderId)}”`;
    const yes = await confirmDialog.ask({
      title: 'Clear memories?',
      message: `Delete all ${label}? This permanently removes every item in that scope. This cannot be undone.`,
      confirmLabel: 'Clear memories',
      danger: true
    });
    if (!yes) return;
    this.memoryClearBusy = true;
    try {
      const result = await clearMemoriesApi(scope, folderId);
      await this.loadMemories();
      void this.loadMemoryStatus();
      toasts.success(result.cleared === 1 ? 'Cleared 1 memory.' : `Cleared ${result.cleared} memories.`);
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.memoryClearBusy = false;
    }
  }

  async clearMemoryTarget() {
    const target = this.memoryClearTarget;
    if (target === 'global') await this.clearMemories('global');
    else await this.clearMemories('project', target);
  }

  async rebuildMemoryIndex() {
    if (this.memoryRebuilding) return;
    this.memoryRebuilding = true;
    try {
      const result = await rebuildMemoryIndexApi();
      toasts.success(result.rebuilt ? 'Memory index rebuilt.' : 'Memory index rebuild finished.');
      await this.loadMemories();
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.memoryRebuilding = false;
    }
  }

  memoryFolderName(folderId: string | null | undefined): string {
    return this.folders.find(folder => folder.id === folderId)?.name ?? 'Project';
  }

  async setConversationMemoryEnabled(enabled: boolean) {
    const conversation = this.currentConversation;
    if (!conversation || this.memoryToggleBusy) return;
    if (this.isGenerating) {
      toasts.warning('Wait for the current response to finish before changing incognito for this chat.');
      return;
    }
    const previous = conversation.memory_enabled;
    this.memoryToggleBusy = true;
    if (this.conversationDetail) {
      this.conversationDetail = {
        ...this.conversationDetail,
        conversation: { ...conversation, memory_enabled: enabled }
      };
    }
    try {
      const updated = await patchConversation(conversation.id, { memory_enabled: enabled });
      if (updated && this.conversationDetail) {
        this.conversationDetail = { ...this.conversationDetail, conversation: updated };
      }
    } catch (cause) {
      if (this.conversationDetail && this.conversationDetail.conversation.id === conversation.id) {
        this.conversationDetail = {
          ...this.conversationDetail,
          conversation: { ...this.conversationDetail.conversation, memory_enabled: previous }
        };
      }
      this.memoryToggleBusy = false;
      this.fail(cause);
      return;
    }
    try {
      // The toggle's pressed state is the feedback. A toast here put
      // an explanation of incognito at the top of the page, and that copy is
      // what the owner asked to be dropped.
      await Promise.all([this.refreshCurrentConversation(), this.loadConversationList()]);
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.memoryToggleBusy = false;
    }
  }

  applyEggsearchStatus(status: EggsearchStatus) {
    this.eggsearchEnabled = status.enabled;
    this.eggsearchConfigured = status.configured;
    this.eggsearchMessage = status.message || (status.enabled ? 'Web search is ready.' : 'Web search is unavailable.');
    this.eggsearchTools = status.tools ?? [];
    this.eggsearchEndpoint = status.endpoint ?? '';
    this.eggsearchVersion = status.server_version ?? '';
    this.eggsearchReadiness = status.readiness ?? (status.enabled ? 'ready' : 'unavailable');
    this.eggsearchCacheAgeMs = status.cache_age_ms ?? null;
    this.eggsearchLastProbeMs = status.last_probe_ms ?? null;
    this.eggsearchLastOkAtMs = status.last_ok_at_ms ?? null;
    this.eggsearchLastError = status.last_error ?? '';
    this.eggsearchProviders = status.providers ?? [];
    this.eggsearchProviderStatusError = status.provider_status_error ?? '';
  }

  async refreshEggsearchStatus() {
    if (this.eggsearchBusy) return;
    this.eggsearchBusy = true;
    try {
      this.applyEggsearchStatus(await eggsearchStatus());
    } catch (cause) {
      this.eggsearchEnabled = false;
      this.eggsearchTools = [];
      this.eggsearchReadiness = 'unavailable';
      this.eggsearchLastError = this.message(cause);
      this.eggsearchProviders = [];
      this.eggsearchProviderStatusError = 'Provider health could not be checked.';
      this.eggsearchMessage = this.message(cause);
    } finally {
      this.eggsearchBusy = false;
    }
  }

  /**
   * Drop everything the signed-in workspace owns: timers, the event
   * subscription, loaded flags and workspace singletons. The next sign-in
   * runs the boot load again instead of trusting stale state.
   */
  private teardownWorkspace(): void {
    if (this.generationPollTimer) {
      clearInterval(this.generationPollTimer);
      this.generationPollTimer = undefined;
    }
    this.workspaceSubscription?.();
    this.workspaceSubscription = null;
    this.bootLoaded = false;
    for (const controller of this.monitorControllers.values()) controller.abort();
    this.monitorControllers.clear();
    this.conversationLease = '';
    this.clearConversation();
    scheduledState.reset();
    botsState.reset();
    petState.reset();
    petLibrary.reset();
    ownerQueueState.reset();
    agentsState.reset();
    spaceState.reset();
    libraryState.reset();
    this.draftFolderId = null;
    this.projectHomeId = '';
    this.projectHomeChats = [];
    this.connections = [];
    this.modelsByConnection = {};
    this.conversations = [];
    this.folders = [];
    // In-flight plugin actions and loads must not repaint or clear state
    // after sign-out; bump both tokens so their settlements are stale.
    this.pluginActionToken += 1;
    this.pluginsLoadToken += 1;
    this.plugins = [];
    this.pluginsLoaded = false;
    this.pluginAddBusy = false;
    this.pluginBusyId = '';
    this.pluginsLoading = false;
    this.pluginsError = '';
    this.editDraftBackup = null;
    this.importPreviewMode = null;
    this.codingWorkspaces = [];
    this.codingWorkspacesLoaded = false;
    this.codingWorkspaceStorage = null;
  }

  dispose() {
    document.removeEventListener('click', this.onDocumentClick);
    document.removeEventListener('keydown', this.onGlobalKeydown);
    window.removeEventListener('online', this.onBrowserOnline);
    window.removeEventListener('offline', this.onBrowserOffline);
    theme.dispose();
    router.dispose();
    if (this.generationPollTimer) clearInterval(this.generationPollTimer);
    this.workspaceSubscription?.();
    this.workspaceSubscription = null;
    for (const controller of this.monitorControllers.values()) controller.abort();
    this.monitorControllers.clear();
  }

  async onRouteChange(route: Route) {
    this.sidebarOpen = false;
    if (route.name === 'connections') {
      document.title = 'Connections · EggUI';
      return;
    }
    if (route.name === 'settings') {
      document.title = 'Settings · EggUI';
      return;
    }
    if (route.name === 'scheduled') {
      document.title = 'Scheduled · EggUI';
      return;
    }
    if (route.name === 'space') {
      document.title = 'Space · EggUI';
      return;
    }
    if (route.name === 'groups') {
      document.title = 'Group board · EggUI';
      return;
    }
    if (route.name === 'queue') {
      document.title = 'Owner queue · EggUI';
      return;
    }
    // The sign-in screen lives outside the app shell.
    if (route.name === 'login') {
      document.title = 'Sign in · EggUI';
      return;
    }
    if (route.name === 'agents') {
      document.title = 'Agents · EggUI';
      return;
    }
    // The work-item queue is its own screen and never selects a
    // conversation.
    if (route.name === 'tasks') {
      document.title = 'Work items · EggUI';
      return;
    }
    // The administrator console.
    if (route.name === 'admin') {
      document.title = 'Administration · EggUI';
      return;
    }
    if (route.name === 'project') {
      const folder = this.folders.find(item => item.id === route.folderId);
      document.title = folder ? `${folder.name} · EggUI` : 'Project · EggUI';
      return;
    }
    document.title = this.currentConversation?.title ? `${this.currentConversation.title} · EggUI` : 'EggUI';
    if (!route.conversationId) {
      if (this.selectedConversationId) this.clearConversation();
      void scheduledState.loadForConversation(null);
      return;
    }
    if (route.conversationId === this.selectedConversationId && this.conversationDetail) return;
    await this.selectConversation(route.conversationId);
  }

  async loadConnections() {
    try {
      this.connections = await fetchConnections();
      this.applySavedDefault();
      for (const connection of this.connections) {
        const cached = this.readStorage(`eggui.models.${connection.id}`);
        if (!cached) continue;
        try { this.modelsByConnection[connection.id] = JSON.parse(cached) as Model[]; }
        catch { /* A stale local catalog is ignored. */ }
      }
      const thinking = this.readStorage('eggui.thinking');
      if (thinking) {
        try { this.thinkingByModel = JSON.parse(thinking) as Record<string, string>; }
        catch { /* A stale thinking preference is ignored. */ }
      }
    } catch (cause) {
      this.fail(cause);
    }
  }

  async loadConversationList() {
    try { this.conversations = await fetchConversations(this.showArchived); }
    catch (cause) { this.fail(cause); }
  }

  async loadFolders() {
    try { this.folders = await fetchFolders(); }
    catch (cause) { this.fail(cause); }
  }

  async selectConversation(id: string) {
    if (!id) {
      this.clearConversation();
      void scheduledState.loadForConversation(null);
      return;
    }
    void scheduledState.loadForConversation(id);
    if (id === this.selectedConversationId && this.conversationDetail) return;
    if (id === this.loadingConversationId) return;
    // A panel request for another conversation never leaks into this load.
    if (this.pendingContextPanel && this.pendingContextPanel.conversationId !== id) {
      this.pendingContextPanel = null;
    }
    if (this.pendingMessageJump && this.pendingMessageJump.conversationId !== id) {
      this.pendingMessageJump = null;
    }
    for (const controller of this.monitorControllers.values()) controller.abort();
    this.monitorControllers.clear();
    this.loadingConversationId = id;
    this.selectedConversationId = id;
    this.mcpConsent = false;
    this.mcpConsentLoading = false;
    this.mcpConsentConversationId = '';
    this.conversationDetail = null;
    this.effectiveContextRequest += 1;
    this.effectiveContext = null;
    this.activeRun = null;
    this.liveText = '';
    this.liveReasoning = '';
    this.liveWidgets = [];
    this.liveWidgetIds.clear();
    this.runError = '';
    this.toolActivity = '';
    this.webEvidenceToken += 1;
    this.webSearchBusy = false;
    this.webEvidence = [];
    this.selectedEvidenceIds = [];
    this.webWarnings = [];
    this.widgetSnapshots = {};
    this.snapshotWrites.clear();
    clearWidgetConsent();
    clearWidgetLinkAttribution();
    clearWidgetLinkThrottle();
    this.contextPanel = null;
    this.editingTitle = false;
    this.titleDraft = '';
    // Leaving a chat mid-edit abandons the edit: its pre-edit draft returns
    // to storage under its own conversation before this chat loads.
    const abandonedEdit = this.takeEditDraftBackup();
    if (abandonedEdit) {
      this.persistDraftUnderOwner(abandonedEdit.ownerId, abandonedEdit.content);
    }
    this.editingMessageId = '';
    if (abandonedEdit && abandonedEdit.ownerId === id) {
      this.messageDraft = abandonedEdit.content;
      this.draftOwnerId = abandonedEdit.ownerId;
    }
    // A conversation can finish loading after the owner has started typing, so
    // the composer text is theirs and a load must never replace it. Text that
    // belongs to another conversation was already stored under that one.
    const ownerTyped = this.draftOwnerId === id || (this.draftOwnerId === '' && Boolean(this.messageDraft));
    if (this.draftOwnerId !== id) {
      if (ownerTyped) {
        // Typed before this conversation was selected, so it was never stored.
        this.saveDraftValue(this.messageDraft);
      } else {
        this.messageDraft = this.readStorage(`eggui.draft.${id}`) ?? '';
      }
    }
    this.pendingAttachments = this.storedAttachments(`eggui.attachments.${id}`);
    await this.validatePendingAttachments();
    try {
      const [detail, snapshots] = await Promise.all([
        fetchConversation(id),
        conversationWidgetSnapshots(id).catch(() => [])
      ]);
      // A load outlives the chat it was started for: the owner can open another
      // one while the history is in flight. A late result must not paint over
      // the chat they are looking at.
      if (this.selectedConversationId !== id) return;
      this.conversationDetail = detail;
      void this.loadEffectiveContext(id, detail.conversation.selected_branch_id);
      this.widgetSnapshots = sanitizeWidgetSnapshots(snapshots);
      this.instructionsDraft = detail.conversation.instructions ?? '';
      const evidenceToken = this.webEvidenceToken;
      const evidence = await conversationEvidence(id).catch(() => [] as WebEvidence[]);
      if (this.selectedConversationId !== id || !this.conversationDetail) return;
      if (evidenceToken === this.webEvidenceToken) this.webEvidence = evidence;
      void this.loadPendingQuestions(id);
      const savedDraft = await getDraft(id);
      if (this.selectedConversationId !== id || !this.conversationDetail) return;
      // The owner's typing wins over the stored copy: the load can complete
      // after they start typing, and their text is not a draft to restore.
      if (savedDraft?.content && !ownerTyped && this.draftOwnerId !== id) {
        this.messageDraft = savedDraft.content;
      }
      const previousRun = await latestRun(id);
      if (this.selectedConversationId !== id || !this.conversationDetail) return;
      if (previousRun) {
        this.selectedConnectionId = previousRun.model_connection_id;
        this.selectedModelId = previousRun.model_id;
        this.rememberThinkingLevel(previousRun.model_connection_id, previousRun.model_id, previousRun.thinking_level);
        this.liveText = previousRun.partial_text;
        this.liveReasoning = previousRun.partial_reasoning;
        this.activeRun = previousRun;
        if (!terminalStatuses.includes(previousRun.status)) {
          this.runStartedAt = previousRun.created_at_ms;
          void this.monitorRun(previousRun);
        } else {
          this.runFinishedAt = previousRun.updated_at_ms;
          if (previousRun.status === 'interrupted') {
            void this.replayRunWidgets(previousRun.id);
          }
        }
      } else {
        this.applySavedDefault(true);
      }
      document.title = `${detail.conversation.title} · EggUI`;
      void this.loadConversationList();
      await tick();
      // A pet's bubble points at one message, so the jump lands on that
      // message rather than on the newest one.
      const jump = this.pendingMessageJump;
      if (jump && jump.conversationId === id) {
        this.pendingMessageJump = null;
        this.scrollToMessage(jump.messageId);
      } else {
        this.scrollToLatest();
      }
      // A Settings "open context" request waits for this conversation's load;
      // selectConversation cleared the panel when it started.
      if (this.pendingContextPanel?.conversationId === id) {
        this.contextPanel = this.pendingContextPanel.panel;
        this.pendingContextPanel = null;
      }
    } catch (cause) {
      if (this.pendingContextPanel?.conversationId === id) this.pendingContextPanel = null;
      if (this.pendingMessageJump?.conversationId === id) this.pendingMessageJump = null;
      this.fail(cause);
    } finally {
      if (this.loadingConversationId === id) this.loadingConversationId = '';
    }
  }

  /**
   * Hold a conversation for a surface outside the chat route.
   *
   * The chat composer's text belongs to the chat it was typed in, so it is
   * held aside while the leased conversation is selected: a load would
   * otherwise store it under the leased conversation and leave the chat with
   * a copy of words that were never typed there.
   */
  async leaseConversation(id: string): Promise<void> {
    if (!id) return;
    // While an edit is active the composer shows the edit text, but the
    // chat's own draft is the pre-edit backup; hold that so returning to the
    // chat restores the owner's draft after the edit is abandoned.
    const backup = this.editDraftBackup;
    const held = backup
      ? { content: backup.content, ownerId: backup.ownerId }
      : { content: this.messageDraft, ownerId: this.draftOwnerId };
    this.leasedDraft = held;
    this.conversationLease = id;
    this.messageDraft = '';
    try {
      await this.selectConversation(id);
    } finally {
      this.messageDraft = held.content;
      this.draftOwnerId = held.ownerId;
    }
  }

  /**
   * Give the selection back.
   *
   * `previousId` is the conversation that was selected before the lease. An
   * empty id means there was none, so the selection is cleared. A null id
   * means the surface is leaving without owning the selection any more: the
   * lease goes and the selection stays with whoever has it. The lease is
   * released first, so the clear path is not blocked by it.
   */
  async releaseConversationLease(previousId: string | null): Promise<void> {
    this.conversationLease = '';
    const held = this.leasedDraft;
    this.leasedDraft = null;
    try {
      if (previousId === null) return;
      if (previousId) await this.selectConversation(previousId);
      else this.clearConversation();
    } finally {
      if (held) {
        this.messageDraft = held.content;
        this.draftOwnerId = held.ownerId;
      }
    }
  }

  clearConversation() {
    // A surface outside the chat route can hold the selection,
    // and the route sync must not take it away.
    if (this.conversationLease && this.conversationLease === this.selectedConversationId) return;
    for (const controller of this.monitorControllers.values()) controller.abort();
    this.monitorControllers.clear();
    this.selectedConversationId = '';
    this.conversationDetail = null;
    this.effectiveContextRequest += 1;
    this.effectiveContext = null;
    this.mcpConsent = true;
    this.mcpConsentLoading = false;
    this.mcpConsentConversationId = '';
    this.activeRun = null;
    this.liveText = '';
    this.liveReasoning = '';
    this.liveWidgets = [];
    this.liveWidgetIds.clear();
    this.runError = '';
    this.toolActivity = '';
    this.workEvents = [];
    this.runStartedAt = null;
    this.runFinishedAt = null;
    this.webEvidenceToken += 1;
    this.webSearchBusy = false;
    this.webEvidence = [];
    this.selectedEvidenceIds = [];
    this.webWarnings = [];
    this.widgetSnapshots = {};
    this.snapshotWrites.clear();
    clearWidgetConsent();
    clearWidgetLinkAttribution();
    clearWidgetLinkThrottle();
    this.pendingAttachments = [];
    this.messageDraft = '';
    this.draftOwnerId = '';
    this.contextPanel = null;
    this.pendingContextPanel = null;
    this.editingTitle = false;
    this.titleDraft = '';
    this.editingMessageId = '';
    this.editDraftBackup = null;
    document.title = 'EggUI';
  }

  openConversation(id: string) {
    this.closeSidebar();
    router.navigate(`/chat/${encodeURIComponent(id)}`);
  }

  /**
   * Open a conversation and scroll to one message.
   *
   * A pet's bubble points at a specific message, so the jump has to survive
   * the conversation loading first.
   */
  openMessage(conversationId: string, messageId: string) {
    if (this.selectedConversationId === conversationId && this.conversationDetail) {
      void tick().then(() => this.scrollToMessage(messageId));
      return;
    }
    this.pendingMessageJump = { conversationId, messageId };
    this.openConversation(conversationId);
  }

  /** Scroll one message into view. A message that is not here is not shown. */
  scrollToMessage(messageId: string) {
    const element = document.getElementById(`message-${messageId}`);
    if (!element) {
      this.scrollToLatest();
      return;
    }
    element.scrollIntoView({ block: 'center', behavior: 'smooth' });
  }

  /**
   * Start a blank chat. Nothing is persisted until the first message is sent,
   * so the sidebar cannot be flooded by clicking New chat.
   */
  async newConversation() {
    this.draftFolderId = null;
    this.clearConversation();
    router.navigate('/chat');
    this.closeSidebar();
    await tick();
    document.getElementById('message-draft')?.focus();
  }

  async deleteConversation(id: string, title: string) {
    const result = await confirmDialog.askWithOption({
      title: 'Delete conversation?',
      message: `“${title}” and all of its branches, drafts, and attachments will be removed. This cannot be undone.`,
      confirmLabel: 'Delete conversation',
      danger: true,
      optionLabel: 'Also delete memories learned from this chat',
      optionHelp: 'Off by default. Memories are kept with their source label when possible. Turning this on permanently deletes memories whose source is this chat.'
    });
    if (!result.confirmed) return;
    try {
      await deleteConversation(id, result.option);
      this.conversations = this.conversations.filter(item => item.id !== id);
      if (result.option) void this.loadMemories();
      void this.loadMemoryStatus();
      if (this.selectedConversationId === id) {
        router.navigate('/chat');
        this.clearConversation();
      }
      toasts.success(result.option ? 'Conversation and its memories deleted.' : 'Conversation deleted.');
    } catch (cause) {
      this.fail(cause);
    }
  }

  async renameConversation(id: string, title: string) {
    if (!title.trim()) return;
    try {
      await patchConversation(id, { title: title.trim() });
      await Promise.all([this.refreshCurrentConversation(), this.loadConversationList()]);
      toasts.success('Conversation renamed.');
    } catch (cause) {
      this.fail(cause);
    }
  }

  async saveTitle(event: SubmitEvent) {
    event.preventDefault();
    if (!this.selectedConversationId || !this.titleDraft.trim()) return;
    try {
      await patchConversation(this.selectedConversationId, { title: this.titleDraft.trim() });
      await this.refreshCurrentConversation();
      this.editingTitle = false;
      await this.loadConversationList();
      toasts.success('Title saved.');
    } catch (cause) {
      this.fail(cause);
    }
  }

  startEditingTitle() {
    this.titleDraft = this.currentConversation?.title ?? '';
    this.editingTitle = true;
  }

  async beginRename(id: string, title: string) {
    if (this.selectedConversationId !== id) {
      await this.selectConversation(id);
      router.navigate(`/chat/${encodeURIComponent(id)}`);
    }
    this.titleDraft = title;
    this.editingTitle = true;
  }

  async togglePinned() {
    if (!this.conversationDetail) return;
    const conversation = this.conversationDetail.conversation;
    try {
      await updateOrganization(conversation.id, { pinned: !conversation.pinned });
      await Promise.all([this.refreshCurrentConversation(), this.loadConversationList()]);
      toasts.success(conversation.pinned ? 'Conversation unpinned.' : 'Conversation pinned.');
    } catch (cause) {
      this.fail(cause);
    }
  }

  async toggleArchived() {
    if (!this.conversationDetail) return;
    const conversation = this.conversationDetail.conversation;
    const wasArchived = conversation.archived;
    try {
      await updateOrganization(conversation.id, { archived: !wasArchived });
      await Promise.all([this.refreshCurrentConversation(), this.loadConversationList()]);
      if (!wasArchived && !this.showArchived) {
        router.navigate('/chat');
        this.clearConversation();
      }
      toasts.success(wasArchived ? 'Conversation restored.' : 'Conversation archived.');
    } catch (cause) {
      this.fail(cause);
    }
  }

  async moveConversationToFolder(id: string, folderId: string) {
    if (this.selectedConversationId !== id) {
      await this.selectConversation(id);
      router.navigate(`/chat/${encodeURIComponent(id)}`);
    }
    await this.moveToFolder(folderId);
  }

  async togglePinnedFor(id: string) {
    if (this.selectedConversationId !== id) {
      await this.selectConversation(id);
      router.navigate(`/chat/${encodeURIComponent(id)}`);
    }
    await this.togglePinned();
  }

  /**
   * Pin/unpin a row without selecting it or navigating. The optimistic update is
   * rolled back only when the row still exists.
   */
  async setPinnedFor(id: string, pinned: boolean) {
    const row = this.conversations.find(item => item.id === id);
    const previous = row?.pinned;
    if (row) row.pinned = pinned;
    try {
      await updateOrganization(id, { pinned });
      await this.loadConversationList();
      if (this.conversationDetail?.conversation.id === id) {
        this.conversationDetail.conversation.pinned = pinned;
      }
      toasts.success(pinned ? 'Chat pinned.' : 'Chat unpinned.');
    } catch (cause) {
      const current = this.conversations.find(item => item.id === id);
      if (current && previous !== undefined) current.pinned = previous;
      this.fail(cause);
    }
  }

  setSidebarWidth(width: number, commit = false) {
    const next = clampSidebarWidth(width);
    this.sidebarWidth = next;
    applySidebarWidth(next);
    if (commit) writeSidebarWidth(browserStorage(), next);
  }

  toggleSidebarSection(id: SidebarSectionId) {
    this.sidebarSections = { ...this.sidebarSections, [id]: !this.sidebarSections[id] };
    writeSidebarSections(browserStorage(), this.sidebarSections);
  }

  openSidebarSection(id: SidebarSectionId) {
    if (this.sidebarSections[id]) return;
    this.sidebarSections = { ...this.sidebarSections, [id]: true };
    writeSidebarSections(browserStorage(), this.sidebarSections);
  }

  async toggleArchivedFor(id: string) {
    if (this.selectedConversationId !== id) {
      await this.selectConversation(id);
      router.navigate(`/chat/${encodeURIComponent(id)}`);
    }
    await this.toggleArchived();
  }

  toggleShowArchived() {
    this.showArchived = !this.showArchived;
    if (!this.showArchived && this.currentConversation?.archived) {
      router.navigate('/chat');
      this.clearConversation();
    }
    void this.loadConversationList();
  }

  async moveToFolder(folderId: string) {
    if (!this.selectedConversationId) return;
    try {
      if (folderId) await assignFolder(this.selectedConversationId, folderId);
      else await unfileConversation(this.selectedConversationId);
      await Promise.all([this.refreshCurrentConversation(), this.loadConversationList()]);
      toasts.success(folderId ? 'Conversation moved.' : 'Conversation removed from project.');
    } catch (cause) {
      this.fail(cause);
    }
  }

  async createFolder(name: string) {
    if (!name.trim()) return;
    try {
      await createFolderApi(name.trim());
      this.folderNameDraft = '';
      await this.loadFolders();
      toasts.success('Project created.');
    } catch (cause) {
      this.fail(cause);
    }
  }

  async createProjectForConversation(conversationId: string, name: string): Promise<boolean> {
    const projectName = name.trim();
    if (!projectName) return false;
    try {
      const folder = await createFolderApi(projectName);
      await assignFolder(conversationId, folder.id);
      await Promise.all([
        this.loadFolders(),
        this.loadConversationList(),
        this.conversationDetail?.conversation.id === conversationId
          ? this.refreshCurrentConversation()
          : Promise.resolve()
      ]);
      toasts.success('Project created and chat moved.');
      return true;
    } catch (cause) {
      this.fail(cause);
      return false;
    }
  }

  /**
   * Apply one project patch and mirror the server response. Throws so a dialog
   * can keep its state and show an inline message; the rename path toasts.
   */
  async saveProject(id: string, patch: FolderPatch): Promise<Folder> {
    const previous = this.folders.find(item => item.id === id);
    if (!previous) throw new Error('That project no longer exists.');
    const updated = await updateFolderApi(id, patch);
    this.folders = this.folders.map(item => item.id === updated.id ? updated : item);
    if (patch.name !== undefined && patch.name !== previous.name) {
      await Promise.all([this.loadConversationList(), this.refreshCurrentConversation().catch(() => {})]);
    }
    if (patch.memory_mode !== undefined && patch.memory_mode !== previous.memory_mode) {
      await Promise.all([this.loadMemoryStatus(), this.loadMemories()]);
    }
    return updated;
  }

  async setProjectPinned(id: string, pinned: boolean) {
    const folder = this.folders.find(item => item.id === id);
    if (!folder || folder.pinned === pinned) return;
    this.folders = this.folders.map(item => item.id === id ? { ...item, pinned } : item);
    try {
      const updated = await updateFolderApi(id, { pinned });
      this.folders = this.folders.map(item => item.id === updated.id ? updated : item);
      toasts.success(pinned ? 'Project pinned.' : 'Project unpinned.');
    } catch (cause) {
      this.folders = this.folders.map(item => item.id === id ? { ...item, pinned: folder.pinned } : item);
      this.fail(cause);
    }
  }

  async deleteProject(id: string) {
    const folder = this.folders.find(item => item.id === id);
    if (!folder) return;
    const confirmed = await confirmDialog.ask({
      title: 'Delete project?',
      message: `Delete project “${folder.name}”? Its chats will move to Recents. Project memory, the project summary, and its instructions will be deleted. This cannot be undone.`,
      confirmLabel: 'Delete project',
      danger: true
    });
    if (!confirmed) return;
    try {
      await deleteFolderApi(id);
      this.folders = this.folders.filter(item => item.id !== id);
      if (this.draftFolderId === id) this.draftFolderId = null;
      if (this.projectRenameId === id) this.cancelProjectRename();
      if (this.projectChatLimits[id]) {
        const next = { ...this.projectChatLimits };
        delete next[id];
        this.projectChatLimits = next;
      }
      if (this.projectHomeId === id) this.projectHomeId = '';
      const route = router.route;
      if (route.name === 'project' && route.folderId === id) router.navigate('/chat');
      await Promise.all([
        this.loadConversationList(),
        this.refreshCurrentConversation().catch(() => {})
      ]);
      toasts.success('Project deleted. Its chats moved to Recents.');
      await tick();
      this.focusProjectsHeading();
    } catch (cause) {
      this.fail(cause);
    }
  }

  /** Start a blank chat that will be filed in this project on first send. */
  async newConversationInFolder(id: string) {
    this.draftFolderId = id;
    this.clearConversation();
    router.navigate('/chat');
    this.closeSidebar();
    await tick();
    document.getElementById('message-draft')?.focus();
  }

  /** The sidebar and Settings act through the bots state module. */
  async createBot(name?: string): Promise<BotRecord | null> {
    return botsState.create(name);
  }

  async renameBot(id: string, name: string): Promise<boolean> {
    return botsState.rename(id, name);
  }

  async pauseBot(id: string): Promise<boolean> {
    return botsState.pause(id);
  }

  /** The shared budget editor saves a per-local-day allowance. */
  async setBotDailyBudget(id: string, budget: number): Promise<boolean> {
    return botsState.setDailyBudget(id, budget);
  }

  /** Wake pacing: the Settings wake panel saves the daily wake ceiling. */
  async setBotWakeCap(id: string, cap: number): Promise<boolean> {
    return botsState.setWakeCap(id, cap);
  }

  /** An extra allowance until the next local midnight. */
  async tempIncreaseBot(id: string, extra: number): Promise<boolean> {
    return botsState.tempIncrease(id, extra);
  }

  async resumeBot(id: string): Promise<boolean> {
    return botsState.resume(id);
  }

  async retireBot(id: string): Promise<boolean> {
    const retired = await botsState.retire(id);
    // A retired bot leaves the sidebar, so its pet leaves with it.
    if (retired) petState.forget(id);
    return retired;
  }

  async reenlistBot(id: string): Promise<boolean> {
    return botsState.reenlist(id);
  }

  async deleteBot(id: string): Promise<boolean> {
    return botsState.deleteBot(id);
  }

  /** A manual wake request; the returned wake may be coalesced. */
  async wakeBot(id: string, reason?: string): Promise<boolean> {
    return botsState.wakeBot(id, reason);
  }

  /** The Settings wake panel loads its recent history on open. */
  async loadBotWakes(id: string, limit?: number): Promise<void> {
    return botsState.loadWakes(id, limit);
  }

  /** The Settings checks panel loads the bot's checks on open. */
  async loadBotChecks(id: string): Promise<void> {
    return botsState.loadChecks(id);
  }

  /** Pause/resume or update a check; the list is refetched. */
  async patchBotCheck(id: string, checkId: string, patch: BotCheckPatch): Promise<boolean> {
    return botsState.patchCheck(id, checkId, patch);
  }

  /** Delete a check; the panel confirms before calling this. */
  async deleteBotCheck(id: string, checkId: string): Promise<boolean> {
    return botsState.deleteCheck(id, checkId);
  }

  /** Run a check now; the refreshed list carries the new run. */
  async runBotCheck(id: string, checkId: string): Promise<boolean> {
    return botsState.runCheck(id, checkId);
  }

  /** The Settings memory panel loads continuity lazily on open. */
  async loadBotContinuity(id: string): Promise<void> {
    return botsState.loadContinuity(id);
  }

  /** Enqueue a dream wake now; the server may coalesce it. */
  async dreamBot(id: string): Promise<boolean> {
    return botsState.dreamBot(id);
  }

  /** Save the local dream hour; the server validates 0..23. */
  async setBotDreamHour(id: string, hour: number): Promise<boolean> {
    return botsState.setDreamHour(id, hour);
  }

  /** Toggle the bot's read-only owner-global context channel. */
  async setBotOwnerContextEnabled(id: string, enabled: boolean): Promise<boolean> {
    return botsState.setOwnerContextEnabled(id, enabled);
  }

  /** Load the composed context the bot's next turn will use. */
  async loadBotContextPreview(
    id: string,
    branchId = '',
    profile: 'chat' | 'wake' = 'chat',
    reason = ''
  ): Promise<void> {
    return botsState.loadContextPreview(id, branchId, profile, reason);
  }

  /**
   * Open the Context panel for a bot from Settings. The conversation
   * may still need to load, so the panel opens after that load completes.
   */
  openBotContext(conversationId: string) {
    this.closeSidebar();
    if (!conversationId) return;
    if (this.selectedConversationId === conversationId && this.conversationDetail) {
      this.contextPanel = 'bot-context';
    } else {
      this.pendingContextPanel = { conversationId, panel: 'bot-context' };
    }
    // The selected conversation may already be loaded while Settings is open,
    // so always route to the chat; the panel opens on arrival either way.
    router.navigate(`/chat/${encodeURIComponent(conversationId)}`);
  }

  /** Save the explicit provider pair; the server validates both. */
  async setBotModel(id: string, connectionId: string, modelId: string): Promise<boolean> {
    return botsState.setModel(id, connectionId, modelId);
  }

  beginProjectRename(id: string) {
    const folder = this.folders.find(item => item.id === id);
    if (!folder) return;
    this.projectRenameId = id;
    this.projectRenameDraft = folder.name;
  }

  cancelProjectRename() {
    this.projectRenameId = '';
    this.projectRenameDraft = '';
  }

  async saveProjectRename(event?: SubmitEvent) {
    event?.preventDefault();
    const id = this.projectRenameId;
    if (!id || this.projectRenameBusy) return;
    const folder = this.folders.find(item => item.id === id);
    if (!folder) {
      this.cancelProjectRename();
      return;
    }
    const name = this.projectRenameDraft.trim();
    if (!name || name === folder.name) {
      this.cancelProjectRename();
      return;
    }
    this.projectRenameBusy = true;
    try {
      await this.saveProject(id, { name });
      this.cancelProjectRename();
      toasts.success('Project renamed.');
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.projectRenameBusy = false;
    }
  }

  private focusProjectsHeading() {
    const toggle = document.querySelector<HTMLElement>('#sidebar-projects-toggle')
      ?? document.querySelector<HTMLElement>('#drawer-projects-toggle');
    toggle?.focus();
  }

  async refreshCurrentConversation() {
    if (!this.selectedConversationId) return;
    const id = this.selectedConversationId;
    const evidenceToken = this.webEvidenceToken;
    const [detail, snapshots] = await Promise.all([
      fetchConversation(id),
      conversationWidgetSnapshots(id).catch(() => [])
    ]);
    if (this.selectedConversationId !== id) return;
    this.conversationDetail = detail;
    this.widgetSnapshots = sanitizeWidgetSnapshots(snapshots);
    await this.loadEffectiveContext(id, detail.conversation.selected_branch_id);
    const evidence = await conversationEvidence(id).catch(() => this.webEvidence);
    if (this.selectedConversationId !== id || !this.conversationDetail) return;
    if (evidenceToken === this.webEvidenceToken) this.webEvidence = evidence;
    document.title = `${detail.conversation.title} · EggUI`;
  }

  async searchHistory(event?: SubmitEvent) {
    event?.preventDefault();
    const query = this.searchQuery;
    const includeArchived = this.showArchived;
    if (!query.trim()) {
      this.searchRequestToken += 1;
      this.searchScope = null;
      this.searchResults = [];
      this.searchOffset = 0;
      this.searchHasMore = false;
      this.searchError = '';
      return;
    }
    const token = ++this.searchRequestToken;
    this.searchScope = { query, includeArchived };
    this.searchError = '';
    this.searchOffset = 0;
    try {
      const results = await searchMessages(query, 0, includeArchived);
      // Only the latest search may paint the dialog; an older query's
      // response arriving late must never replace a newer query's results.
      if (token !== this.searchRequestToken) return;
      this.searchResults = results;
      this.searchHasMore = results.length === 20;
    } catch (cause) {
      if (token === this.searchRequestToken) this.searchError = this.message(cause);
    }
  }

  async moreSearchResults() {
    // Paging continues the query/archive scope that produced the current
    // results, not whatever has since been typed into the input.
    const scope = this.searchScope ?? { query: this.searchQuery, includeArchived: this.showArchived };
    if (!scope.query.trim()) return;
    const token = ++this.searchRequestToken;
    const offset = this.searchOffset + 20;
    try {
      const next = await searchMessages(scope.query, offset, scope.includeArchived);
      if (token !== this.searchRequestToken) return;
      this.searchOffset = offset;
      this.searchResults = [...this.searchResults, ...next];
      this.searchHasMore = next.length === 20;
      this.searchError = '';
    } catch (cause) {
      if (token === this.searchRequestToken) this.searchError = this.message(cause);
    }
  }

  async repairSearchIndex() {
    try {
      await rebuildSearchIndex();
      this.searchError = '';
      toasts.success('Local search index rebuilt.');
    } catch (cause) {
      this.searchError = this.message(cause);
    }
  }

  async openSearchResult(result: SearchResult) {
    this.searchDialogOpen = false;
    if (this.selectedConversationId !== result.conversation_id) {
      await this.selectConversation(result.conversation_id);
      router.navigate(`/chat/${encodeURIComponent(result.conversation_id)}`);
    }
    if (this.conversationDetail?.conversation.selected_branch_id !== result.branch_id) {
      await this.activateBranch(result.branch_id);
    }
    await tick();
    document.getElementById(`message-${result.message_id}`)?.scrollIntoView({ block: 'center' });
  }

  async saveInstructions(event: SubmitEvent) {
    event.preventDefault();
    if (!this.selectedConversationId) return;
    this.instructionsSaving = true;
    try {
      await patchConversation(this.selectedConversationId, { instructions: this.instructionsDraft });
      await this.refreshCurrentConversation();
      this.instructionsDraft = this.conversationDetail?.conversation.instructions ?? '';
      toasts.success('Instructions saved.');
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.instructionsSaving = false;
    }
  }

  async toggleModelWebSearch(checked: boolean) {
    if (!this.selectedConversationId || !this.eggsearchEnabled || !this.webSearchEnabled) return;
    try {
      await patchConversation(this.selectedConversationId, { model_web_search: checked });
      await this.refreshCurrentConversation();
    } catch (cause) {
      this.fail(cause);
    }
  }

  async toggleModelUi(checked: boolean) {
    if (!this.selectedConversationId) return;
    try {
      await patchConversation(this.selectedConversationId, { model_ui: checked });
      await this.refreshCurrentConversation();
    } catch (cause) {
      this.fail(cause);
    }
  }

  /**
   * MCP tools need an explicit per-conversation opt-in. A new
   * conversation starts false, so the first use asks again.
   */
  async loadMcpConsent(): Promise<void> {
    const id = this.selectedConversationId;
    if (!id) {
      this.mcpConsent = true;
      this.mcpConsentConversationId = '';
      return;
    }
    this.mcpConsentConversationId = id;
    this.mcpConsentLoading = true;
    try {
      const result = await getMcpConsent(id);
      if (this.mcpConsentConversationId === id) this.mcpConsent = result.allowed;
    } catch {
      if (this.mcpConsentConversationId === id) this.mcpConsent = false;
    } finally {
      this.mcpConsentLoading = false;
    }
  }

  async toggleMcpConsent(checked: boolean): Promise<void> {
    const id = this.selectedConversationId;
    if (!id) {
      this.mcpConsent = checked;
      return;
    }
    const previous = this.mcpConsent;
    this.mcpConsent = checked;
    try {
      await setMcpConsent(id, checked);
    } catch (cause) {
      this.mcpConsent = previous;
      this.fail(cause);
    }
  }

  async toggleModelPlugins(checked: boolean) {
    if (!this.selectedConversationId) return;
    try {
      await patchConversation(this.selectedConversationId, { model_plugins: checked });
      await this.refreshCurrentConversation();
    } catch (cause) {
      this.fail(cause);
    }
  }

  async loadPlugins(): Promise<void> {
    const token = ++this.pluginsLoadToken;
    this.pluginsLoading = true;
    this.pluginsError = '';
    try {
      const plugins = await fetchPlugins();
      // Only the last-started load paints the list; an older answer (or its
      // failure) must never overwrite a newer one.
      if (this.pluginsLoadToken !== token) return;
      this.plugins = plugins;
      this.pluginsLoaded = true;
    } catch (cause) {
      if (this.pluginsLoadToken !== token) return;
      this.pluginsError = this.message(cause);
    } finally {
      if (this.pluginsLoadToken === token) this.pluginsLoading = false;
    }
  }

  async addPlugin(input: PluginAddInput): Promise<PluginSummary | undefined> {
    if (this.pluginAddBusy || this.pluginBusyId) return undefined;
    const token = ++this.pluginActionToken;
    this.pluginAddBusy = true;
    this.pluginsError = '';
    try {
      const created = await addPluginApi(input);
      if (this.pluginActionToken !== token) return created;
      await this.loadPlugins();
      return created;
    } catch (cause) {
      if (this.pluginActionToken !== token) return undefined;
      this.pluginsError = this.message(cause);
      toasts.error(this.pluginsError);
      return undefined;
    } finally {
      if (this.pluginActionToken === token) this.pluginAddBusy = false;
    }
  }

  async updatePlugin(id: string, input: PluginPatchInput): Promise<PluginSummary | undefined> {
    if (this.pluginBusyId || this.pluginAddBusy) return undefined;
    const token = ++this.pluginActionToken;
    this.pluginBusyId = id;
    this.pluginsError = '';
    try {
      const updated = await patchPluginApi(id, input);
      if (this.pluginActionToken !== token) return updated;
      await this.loadPlugins();
      return updated;
    } catch (cause) {
      if (this.pluginActionToken !== token) return undefined;
      this.pluginsError = this.message(cause);
      toasts.error(this.pluginsError);
      return undefined;
    } finally {
      if (this.pluginActionToken === token) this.pluginBusyId = '';
    }
  }

  async removePlugin(id: string): Promise<boolean> {
    if (this.pluginBusyId || this.pluginAddBusy) return false;
    const token = ++this.pluginActionToken;
    this.pluginBusyId = id;
    this.pluginsError = '';
    try {
      await deletePluginApi(id);
      if (this.pluginActionToken !== token) return true;
      await this.loadPlugins();
      return true;
    } catch (cause) {
      if (this.pluginActionToken !== token) return false;
      this.pluginsError = this.message(cause);
      toasts.error(this.pluginsError);
      return false;
    } finally {
      if (this.pluginActionToken === token) this.pluginBusyId = '';
    }
  }

  async testPlugin(id: string): Promise<PluginSummary | undefined> {
    if (this.pluginBusyId || this.pluginAddBusy) return undefined;
    const token = ++this.pluginActionToken;
    this.pluginBusyId = id;
    this.pluginsError = '';
    try {
      const summary = await testPluginApi(id);
      if (this.pluginActionToken !== token) return summary;
      await this.loadPlugins();
      return summary;
    } catch (cause) {
      if (this.pluginActionToken !== token) return undefined;
      this.pluginsError = this.message(cause);
      toasts.error(this.pluginsError);
      return undefined;
    } finally {
      if (this.pluginActionToken === token) this.pluginBusyId = '';
    }
  }

  async pluginTools(id: string): Promise<PluginTools | undefined> {
    try {
      return await fetchPluginTools(id);
    } catch (cause) {
      this.pluginsError = this.message(cause);
      return undefined;
    }
  }

  async pluginWidgetSession(id: string, resourceUri: string): Promise<PluginUiSession> {
    return createPluginUiSession(id, resourceUri);
  }

  /** Best-effort release; an expired or already-released token is harmless. */
  async releasePluginUiSession(id: string, token: string): Promise<void> {
    try {
      await releasePluginUiSessionApi(id, token);
    } catch {
      // Sessions also expire server-side; teardown must never block the UI.
    }
  }

  async pluginWidgetHtml(id: string, resourceId: string, signal?: AbortSignal): Promise<string> {
    return fetchPluginUiResource(id, resourceId, signal);
  }

  async callPluginWidgetTool(id: string, tool: string, args: Record<string, unknown>): Promise<PluginCallResult> {
    return callPluginToolApi(id, { tool, arguments: args, source: 'widget' });
  }

  messageWidgets(contentJson: string): WidgetPart[] {
    return parseWidgetParts(contentJson);
  }

  /**
   * Replay persisted `widget_ready` events for a terminal run that was
   * interrupted before the assistant message was committed. The plugin is
   * never called again; the event journal is the only source.
   */
  async replayRunWidgets(runId: string): Promise<void> {
    const controller = new AbortController();
    try {
      await streamRunEvents(runId, 0, controller.signal, item => {
        if (item.event.type !== 'widget_ready') return;
        const widget = liveWidgetPart(item.event as unknown as Record<string, unknown>);
        if (widget && !this.liveWidgetIds.has(widget.widget_id)) {
          this.liveWidgetIds.add(widget.widget_id);
          this.liveWidgets = [...this.liveWidgets, widget].slice(0, MAX_MESSAGE_WIDGETS);
        }
      });
    } catch {
      // Historical replay is best effort; the stored journal remains intact.
    } finally {
      controller.abort();
    }
  }

  async loadModels(connectionId = this.selectedConnectionId, selectDefault = true) {
    if (!connectionId) return;
    // A discovery that outlives its connection must not resurrect its cache,
    // storage entry, default selection or error toast after removal.
    const known = this.connections.some(item => item.id === connectionId);
    const removed = () => known && !this.connections.some(item => item.id === connectionId);
    this.checkingId = connectionId;
    try {
      const result = await fetchModels(connectionId);
      if (removed()) return;
      this.modelsByConnection[connectionId] = result;
      this.store(`eggui.models.${connectionId}`, JSON.stringify(result));
      if (selectDefault && connectionId === this.selectedConnectionId && !this.selectedModelId && result.length) {
        const preferred = this.defaultModel.startsWith(`${connectionId}:`) ? this.defaultModel.slice(connectionId.length + 1) : '';
        this.selectedModelId = result.some(item => item.id === preferred) ? preferred : result[0].id;
      }
      return result;
    } catch (cause) {
      if (removed()) return;
      this.fail(cause);
    } finally {
      if (this.checkingId === connectionId) this.checkingId = '';
    }
  }

  async sendMessage(event?: SubmitEvent): Promise<boolean | void> {
    event?.preventDefault();
    if (!this.canSend) return false;
    // The chat composer owns the draft, so it clears it after the send. A
    // surface that keeps its own text calls `sendText` and the
    // chat draft stays where it is.
    const editing = Boolean(this.editingMessageId);
    const draft = this.messageDraft;
    const sent = await this.sendText(draft);
    if (!sent) return false;
    // The owner may have moved to another chat while the request was in
    // flight; only clear the draft that belonged to the submitted send.
    // An edit submission restores the pre-edit draft in `sendText`, so it
    // must survive even when the restored text equals the submitted edit.
    if (!editing && this.selectedConversationId === this.sendOwnerId && this.messageDraft === draft) {
      this.messageDraft = '';
      this.draftOwnerId = '';
    }
    return true;
  }

  /**
   * Send a string into the selected conversation.
   *
   * The chat composer reads the owner draft and calls this. The Space page
   * pane keeps its own draft string and calls this too, so a pane send never
   * reads, writes or clears the chat composer's text.
   */
  async sendText(text: string): Promise<boolean> {
    if (this.submissionInFlight || this.isGenerating) return false;
    const directive = splitDeepResearchMention(text);
    if (!directive.content.trim() && !this.pendingAttachments.length) return false;
    if (!this.selectedConnectionId || !this.selectedModelId) {
      this.runError = 'Choose a model before sending a message.';
      return false;
    }
    if (this.maxMessageBytes > 0 && new TextEncoder().encode(directive.content).byteLength > this.maxMessageBytes) {
      this.runError = 'That message is longer than the limit.';
      return false;
    }
    // Everything this send owns is captured before the first await: the
    // target conversation, its draft, attachments, evidence and model. The
    // latch is synchronous, so a second submit cannot start a second run.
    this.submissionInFlight = true;
    this.sendOwnerId = '';
    const submittedEditId = this.editingMessageId;
    const submittedConversationId = this.selectedConversationId;
    const initialPending = [...this.pendingAttachments];
    const evidenceIds = [...this.selectedEvidenceIds];
    const connectionId = this.selectedConnectionId;
    const modelId = this.selectedModelId;
    const thinkingLevel = this.selectedThinkingLevel;
    const folderId = this.draftFolderId;
    const mcpConsent = this.mcpConsent;
    let ownerId = submittedConversationId;
    try {
      this.runError = '';
      let pending = initialPending;
      if (pending.length) {
        const validated = await this.validateAttachments(pending);
        pending = validated.valid;
        if (this.selectedConversationId === submittedConversationId && validated.changed) {
          this.pendingAttachments = pending;
          this.persistPendingAttachments();
        }
        if (!pending.length && !directive.content.trim()) {
          this.runError = 'The attached file is no longer available. Choose another file or type a message.';
          return false;
        }
      }
      if (!ownerId) {
        // The route is the authority on which conversation the
        // owner is sending into. If it names one that the app has not bound
        // yet, bind it instead of making a second conversation for itself.
        // A folder draft is an explicit "new chat" and always makes one.
        const routed = folderId
          ? ''
          : router.route.name === 'chat'
            ? (router.route.conversationId ?? '')
            : '';
        if (routed) {
          ownerId = routed;
          await this.selectConversation(routed);
          if (this.selectedConversationId === routed) {
            this.messageDraft = text;
            // Uploads made before the first message belong to this chat.
            this.pendingAttachments = pending;
            this.persistPendingAttachments();
          }
          this.removeStorage('eggui.attachments.draft');
        } else {
          const created = await createConversation(folderId ?? undefined, mcpConsent);
          ownerId = created.id;
          if (this.draftFolderId === folderId) this.draftFolderId = null;
          this.conversations = [created, ...this.conversations.filter(item => item.id !== created.id)];
          if (this.selectedConversationId === submittedConversationId) {
            await this.selectConversation(created.id);
            if (this.selectedConversationId === created.id) {
              router.navigate(`/chat/${encodeURIComponent(created.id)}`);
              this.messageDraft = text;
              // Uploads made before the first message belong to this new chat.
              this.pendingAttachments = pending;
              this.persistPendingAttachments();
            }
          }
          this.removeStorage('eggui.attachments.draft');
        }
      }
      let run: Run;
      if (submittedEditId) {
        const editingId = submittedEditId;
        const branch = await createEditMessage(ownerId, editingId, directive.content, directive.tool);
        if (this.selectedConversationId === ownerId) await this.refreshCurrentConversation();
        run = await generateFromMessage(branch.tip_message_id!, connectionId, modelId, thinkingLevel || null);
        if (this.selectedConversationId === ownerId && this.editingMessageId === editingId) {
          this.editingMessageId = '';
        }
      } else {
        run = await startRun(ownerId, {
          user_content: directive.content,
          tool: directive.tool,
          attachment_ids: pending.map(item => item.id),
          evidence_ids: evidenceIds,
          model_connection_id: connectionId,
          model_id: modelId,
          thinking_level: thinkingLevel || null
        });
      }
      // The server accepted the run: it belongs to `ownerId` from here on.
      // Track and monitor it before draft cleanup so a failing DELETE cannot
      // hide the run or invite a second submit.
      this.sendOwnerId = ownerId;
      this.setConversationGenerating(run.conversation_id, true);
      if (this.selectedConversationId === ownerId) {
        this.activeRun = run;
        this.liveText = '';
        this.liveReasoning = '';
        this.liveWidgets = [];
        this.liveWidgetIds.clear();
        this.workEvents = [];
        this.runStartedAt = run.created_at_ms;
        this.runFinishedAt = null;
        this.usage = { input: null, output: null };
        this.pendingAttachments = [];
        this.showJumpToLatest = false;
        void this.monitorRun(run);
      }
      // Draft cleanup is best effort and strictly for the submitted
      // conversation; a rejected DELETE must not fail the send.
      try {
        if (submittedEditId) {
          // Editing a past prompt must not lose the unsent draft that was in
          // the composer before the edit began: put it back under its owner
          // instead of deleting it. The edit text itself was never a draft.
          const backup = this.takeEditDraftBackup();
          if (backup) {
            this.persistDraftUnderOwner(backup.ownerId, backup.content);
            if (this.selectedConversationId === backup.ownerId) {
              this.messageDraft = backup.content;
              this.draftOwnerId = backup.ownerId;
            }
          } else {
            this.removeStorage(`eggui.draft.${ownerId}`);
            if (this.selectedConversationId === ownerId && this.draftSaveTimer) {
              clearTimeout(this.draftSaveTimer);
              this.draftSaveTimer = undefined;
            }
            await clearDraftApi(ownerId);
          }
        } else {
          this.editDraftBackup = null;
          this.removeStorage(`eggui.draft.${ownerId}`);
          if (this.selectedConversationId === ownerId && this.draftSaveTimer) {
            clearTimeout(this.draftSaveTimer);
            this.draftSaveTimer = undefined;
          }
          await clearDraftApi(ownerId);
        }
        this.removeStorage(`eggui.attachments.${ownerId}`);
        this.removeStorage('eggui.attachments.draft');
      } catch {
        // The run is already tracked; cleanup stays non-fatal.
      }
      if (this.selectedConversationId === ownerId) {
        await this.refreshCurrentConversation();
        await tick();
        this.scrollToLatest();
      }
      return true;
    } catch (cause) {
      if (this.selectedConversationId === ownerId) this.runError = this.message(cause);
      return false;
    } finally {
      this.submissionInFlight = false;
    }
  }

  async runWebSearch(event: SubmitEvent) {
    event.preventDefault();
    const conversationId = this.selectedConversationId;
    const query = this.webSearchQuery;
    if (!conversationId || !query.trim() || !this.eggsearchEnabled) return;
    const request = ++this.webEvidenceToken;
    this.webSearchBusy = true;
    this.webWarnings = [];
    try {
      const response = await searchWeb(conversationId, query);
      // A late answer for another chat (or a superseded request) must never
      // replace the evidence or open Sources for the current conversation.
      if (request !== this.webEvidenceToken || this.selectedConversationId !== conversationId) return;
      this.webEvidence = response.results;
      this.webWarnings = response.warnings;
      this.selectedEvidenceIds = [];
      this.contextPanel = 'sources';
    } catch (cause) {
      if (request === this.webEvidenceToken && this.selectedConversationId === conversationId) this.fail(cause);
    } finally {
      if (request === this.webEvidenceToken) this.webSearchBusy = false;
    }
  }

  async fetchWebSource(id: string) {
    const conversationId = this.selectedConversationId;
    if (!conversationId) return;
    const request = ++this.webEvidenceToken;
    this.webSearchBusy = true;
    try {
      const fetched = await fetchEvidence(conversationId, id);
      if (request !== this.webEvidenceToken || this.selectedConversationId !== conversationId) return;
      this.webEvidence = this.webEvidence.map(item => item.id === fetched.id ? fetched : item);
    } catch (cause) {
      if (request === this.webEvidenceToken && this.selectedConversationId === conversationId) this.fail(cause);
    } finally {
      if (request === this.webEvidenceToken) this.webSearchBusy = false;
    }
  }

  toggleEvidence(id: string) {
    this.selectedEvidenceIds = this.selectedEvidenceIds.includes(id)
      ? this.selectedEvidenceIds.filter(item => item !== id)
      : [...this.selectedEvidenceIds, id].slice(0, 5);
  }

  private pendingAttachmentsKey(ownerId = this.selectedConversationId): string {
    return ownerId
      ? `eggui.attachments.${ownerId}`
      : 'eggui.attachments.draft';
  }

  private persistPendingAttachments() {
    this.store(this.pendingAttachmentsKey(), JSON.stringify(this.pendingAttachments));
  }

  private storedAttachments(key: string): Attachment[] {
    try {
      const raw = this.readStorage(key);
      const parsed = raw ? JSON.parse(raw) as unknown : null;
      return Array.isArray(parsed) ? parsed as Attachment[] : [];
    } catch {
      return [];
    }
  }

  private updateUpload(id: string, patch: Partial<AttachmentUpload>) {
    this.attachmentUploads = this.attachmentUploads.map(item => item.id === id ? { ...item, ...patch } : item);
  }

  private async uploadOne(file: File, ownerId = this.selectedConversationId) {
    const ownerKey = this.pendingAttachmentsKey(ownerId);
    const id = typeof crypto.randomUUID === 'function'
      ? crypto.randomUUID()
      : `upload-${Date.now()}-${Math.random().toString(16).slice(2)}`;
    this.attachmentUploads = [...this.attachmentUploads, { id, name: file.name, percent: 0, status: 'uploading' }];
    this.uploadFilesById.set(id, file);
    const controller = new AbortController();
    this.uploadControllers.set(id, controller);
    const stillOwned = () => this.selectedConversationId === ownerId;
    try {
      const attachment = await uploadAttachment(file, {
        signal: controller.signal,
        onProgress: (percent) => {
          if (!stillOwned()) return;
          this.updateUpload(id, percent >= 100 ? { percent, status: 'reading' } : { percent });
        }
      });
      if (stillOwned()) {
        this.pendingAttachments = [...this.pendingAttachments, attachment];
        this.persistPendingAttachments();
      } else {
        // The chat that started the upload owns the finished attachment even
        // though another chat is on screen now.
        const stored = this.storedAttachments(ownerKey);
        if (!stored.some(item => item.id === attachment.id)) {
          this.store(ownerKey, JSON.stringify([...stored, attachment]));
        }
      }
      this.attachmentUploads = this.attachmentUploads.filter(item => item.id !== id);
      this.uploadFilesById.delete(id);
    } catch (cause) {
      if (cause instanceof DOMException && cause.name === 'AbortError') {
        this.attachmentUploads = this.attachmentUploads.filter(item => item.id !== id);
        this.uploadFilesById.delete(id);
      } else if (stillOwned()) {
        this.updateUpload(id, { status: 'failed', error: this.message(cause) });
      } else {
        // Do not leave one chat's failed upload row in another chat's composer.
        this.attachmentUploads = this.attachmentUploads.filter(item => item.id !== id);
        this.uploadFilesById.delete(id);
      }
    } finally {
      this.uploadControllers.delete(id);
    }
  }

  abortUpload(id: string) {
    this.uploadControllers.get(id)?.abort();
  }

  dismissUpload(id: string) {
    this.attachmentUploads = this.attachmentUploads.filter(item => item.id !== id);
    this.uploadFilesById.delete(id);
  }

  async retryUpload(id: string) {
    const file = this.uploadFilesById.get(id);
    if (!file) return;
    this.attachmentUploads = this.attachmentUploads.filter(item => item.id !== id);
    await this.uploadOne(file);
  }

  /**
   * Upload at most three files concurrently. Each file keeps its own row and
   * failure, so one rejected file never blocks the rest. Preflight is only an
   * early explanation; the server remains authoritative.
   */
  async uploadFiles(files: FileList | File[]) {
    // Every file in this batch belongs to the chat that accepted it, even if
    // the owner switches while earlier files are still uploading.
    const ownerId = this.selectedConversationId;
    const slots = Math.max(0, maxAttachmentsPerMessage - this.pendingAttachments.length - this.attachmentUploads.filter(item => item.status === 'uploading' || item.status === 'reading').length);
    const accepted: File[] = [];
    for (const file of Array.from(files)) {
      if (accepted.length >= slots) {
        toasts.warning(`A message can include at most ${maxAttachmentsPerMessage} files.`);
        break;
      }
      if (file.size === 0) {
        toasts.warning(`${file.name} is empty. Choose a file that contains data.`);
        continue;
      }
      if (file.size > maxAttachmentBytes) {
        toasts.warning(`${file.name} is larger than the 25 MiB limit.`);
        continue;
      }
      if (isImageFile(file) && !this.canAttachImages) {
        toasts.warning(`${file.name}: ${this.imageAttachmentMessage}`);
        continue;
      }
      accepted.push(file);
    }
    let cursor = 0;
    const workers = Array.from({ length: Math.min(maxConcurrentUploads, accepted.length) }, async () => {
      while (cursor < accepted.length) {
        const file = accepted[cursor];
        cursor += 1;
        await this.uploadOne(file, ownerId);
      }
    });
    await Promise.all(workers);
  }

  async addAttachments(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    await this.uploadFiles(Array.from(input.files ?? []));
    input.value = '';
  }

  dropAttachments(event: DragEvent) {
    event.preventDefault();
    if (event.dataTransfer?.files.length) void this.uploadFiles(event.dataTransfer.files);
  }

  pasteAttachments(event: ClipboardEvent) {
    const files = Array.from(event.clipboardData?.files ?? []);
    const items = Array.from(event.clipboardData?.items ?? [])
      .filter(item => item.kind === 'file')
      .map(item => item.getAsFile())
      .filter((file): file is File => Boolean(file));
    const all = files.length ? files : items;
    if (!all.length) return;
    event.preventDefault();
    void this.uploadFiles(all);
  }

  /**
   * Add saved files to the composer without uploading. The
   * attachment ids are the reuse contract; bytes are never copied.
   */
  addLibraryAttachments(assets: LibraryAsset[]) {
    const existing = new Set(this.pendingAttachments.map(item => item.id));
    const additions = assets
      .filter(asset => !existing.has(asset.attachment_id))
      .map(libraryAttachment);
    if (!additions.length) {
      toasts.info('Those files are already attached.');
      return;
    }
    const room = Math.max(0, maxAttachmentsPerMessage - this.pendingAttachments.length);
    const accepted = additions.slice(0, room);
    if (accepted.length < additions.length) {
      toasts.warning(`A message can include at most ${maxAttachmentsPerMessage} files.`);
    }
    if (!accepted.length) return;
    this.pendingAttachments = [...this.pendingAttachments, ...accepted];
    this.persistPendingAttachments();
  }

  /**
   * "Use in chat": attach the saved file to the current composer. With no
   * selected chat, start from a blank composer; older servers support attaching before
   * the first message, so no empty conversation is persisted.
   */
  async useLibraryAsset(asset: LibraryAsset) {
    const conversationId = this.selectedConversationId;
    if (!conversationId) this.clearConversation();
    const attachment = libraryAttachment(asset);
    this.pendingAttachments = [
      attachment,
      ...this.pendingAttachments.filter(item => item.id !== attachment.id)
    ].slice(0, maxAttachmentsPerMessage);
    this.persistPendingAttachments();
    router.navigate(conversationId ? `/chat/${encodeURIComponent(conversationId)}` : '/chat');
  }

  private async validateAttachments(items: Attachment[]): Promise<{ valid: Attachment[]; changed: boolean }> {
    const valid: Attachment[] = [];
    let changed = false;
    for (const item of items) {
      try {
        const meta = await fetchAttachmentMeta(item.id);
        valid.push({ ...item, kind: meta.kind, extraction: meta.extraction });
      } catch (cause) {
        if (cause instanceof ApiRequestError && cause.status === 404) {
          changed = true;
        } else {
          valid.push(item);
        }
      }
    }
    return { valid, changed };
  }

  async validatePendingAttachments() {
    if (!this.pendingAttachments.length) return;
    const ownerId = this.selectedConversationId;
    const validated = await this.validateAttachments([...this.pendingAttachments]);
    // The owner can move to another chat while attachment metadata is in
    // flight; a stale answer must not rewrite the new chat's pending files.
    if (!validated.changed || this.selectedConversationId !== ownerId) return;
    this.pendingAttachments = validated.valid;
    this.persistPendingAttachments();
  }

  async removePendingAttachment(id: string) {
    const item = this.pendingAttachments.find(entry => entry.id === id);
    const dropChip = () => {
      this.pendingAttachments = this.pendingAttachments.filter(entry => entry.id !== id);
      this.persistPendingAttachments();
    };
    // A Library chip references saved bytes; removing the chip never deletes
    // the asset. Drafts from before assets tracked a source have none, so a 409 from the
    // DELETE below is treated as "already saved" too.
    if (item?.source === 'library') {
      dropChip();
      return;
    }
    try {
      await deleteAttachment(id);
      dropChip();
    } catch (cause) {
      // A 404 means another tab or the server already removed it. Dropping the
      // chip locally is the honest recovery; a real failure stays visible.
      if (cause instanceof ApiRequestError && cause.status === 404) {
        dropChip();
        return;
      }
      if (cause instanceof ApiRequestError && cause.status === 409) {
        toasts.info(`${item?.name ?? 'This file'} is saved in Library. The chip was removed and the file was kept.`);
        dropChip();
        return;
      }
      this.fail(cause);
    }
  }

  async retryLastRun() {
    if (!this.activeRun || this.activeRun.status !== 'failed') return;
    if (this.submissionInFlight || this.isGenerating) return;
    const ownerId = this.selectedConversationId;
    const failedRunId = this.activeRun.id;
    this.submissionInFlight = true;
    this.runError = '';
    try {
      const run = await createRetryRun(failedRunId);
      if (this.selectedConversationId !== ownerId) {
        // The owner moved on while the retry was starting; the run still
        // exists for its own conversation and is picked up when they return.
        void this.loadConversationList();
        return;
      }
      this.activeRun = run;
      this.liveText = '';
      this.liveReasoning = '';
      this.liveWidgets = [];
      this.liveWidgetIds.clear();
      this.workEvents = [];
      this.runStartedAt = run.created_at_ms;
      this.runFinishedAt = null;
      this.setConversationGenerating(run.conversation_id, true);
      this.usage = { input: null, output: null };
      await tick();
      void this.monitorRun(run);
    } catch (cause) {
      if (this.selectedConversationId === ownerId) this.fail(cause);
    } finally {
      this.submissionInFlight = false;
    }
  }

  async editPrompt(id: string, content: string) {
    // Keep the first pre-edit draft even if the owner picks another prompt
    // to edit before cancelling or submitting.
    if (!this.editDraftBackup) {
      this.editDraftBackup = {
        content: this.messageDraft,
        ownerId: this.selectedConversationId || this.draftOwnerId
      };
    }
    this.editingMessageId = id;
    this.messageDraft = content;
    this.draftOwnerId = this.selectedConversationId;
    await tick();
    document.getElementById('message-draft')?.focus();
  }

  cancelEdit() {
    const backup = this.takeEditDraftBackup();
    this.editingMessageId = '';
    if (!backup) {
      this.messageDraft = '';
      this.draftOwnerId = '';
      return;
    }
    if (this.selectedConversationId === backup.ownerId) {
      this.messageDraft = backup.content;
      this.draftOwnerId = backup.ownerId;
    }
    this.persistDraftUnderOwner(backup.ownerId, backup.content);
  }

  private takeEditDraftBackup(): { content: string; ownerId: string } | null {
    const backup = this.editDraftBackup;
    this.editDraftBackup = null;
    return backup;
  }

  /** Persist a draft under its own conversation, never the currently selected one. */
  private persistDraftUnderOwner(ownerId: string, content: string): void {
    if (this.draftSaveTimer) {
      clearTimeout(this.draftSaveTimer);
      this.draftSaveTimer = undefined;
    }
    if (!ownerId) return;
    this.store(`eggui.draft.${ownerId}`, content);
    this.draftSaveTimer = setTimeout(() => {
      void saveDraftApi(ownerId, content).catch(() => {});
    }, 300);
  }

  async regenerate(id: string) {
    if (this.submissionInFlight || this.isGenerating) return;
    if (!this.selectedConnectionId || !this.selectedModelId) {
      toasts.error('Choose a connection and model before regenerating.');
      return;
    }
    const ownerId = this.selectedConversationId;
    const connectionId = this.selectedConnectionId;
    const modelId = this.selectedModelId;
    const thinkingLevel = this.selectedThinkingLevel || null;
    this.submissionInFlight = true;
    this.runError = '';
    try {
      const run = await regenerateMessage(id, connectionId, modelId, thinkingLevel);
      if (this.selectedConversationId !== ownerId) {
        void this.loadConversationList();
        return;
      }
      this.activeRun = run;
      this.liveText = '';
      this.liveReasoning = '';
      this.liveWidgets = [];
      this.liveWidgetIds.clear();
      this.workEvents = [];
      this.runStartedAt = run.created_at_ms;
      this.runFinishedAt = null;
      this.setConversationGenerating(run.conversation_id, true);
      this.usage = { input: null, output: null };
      await this.refreshCurrentConversation();
      if (this.selectedConversationId !== ownerId) return;
      await tick();
      void this.monitorRun(run);
    } catch (cause) {
      if (this.selectedConversationId === ownerId) this.fail(cause);
    } finally {
      this.submissionInFlight = false;
    }
  }

  async branchInNewChat(messageId: string) {
    if (this.isGenerating) return;
    this.runError = '';
    try {
      const created = await branchMessage(messageId);
      this.conversations = [created, ...this.conversations.filter(item => item.id !== created.id)];
      await this.selectConversation(created.id);
      router.navigate(`/chat/${encodeURIComponent(created.id)}`);
      toasts.success('Branched into a new chat.');
    } catch (cause) {
      this.fail(cause);
    }
  }

  async activateBranch(branchId: string) {
    if (!this.selectedConversationId) return;
    try {
      const oldRunId = this.activeRun?.id;
      if (oldRunId) {
        this.monitorControllers.get(oldRunId)?.abort();
        this.monitorControllers.delete(oldRunId);
      }
      this.activeRun = null;
      this.liveText = '';
      this.liveReasoning = '';
      this.liveWidgets = [];
      this.liveWidgetIds.clear();
      this.toolActivity = '';
      this.workEvents = [];
      this.runStartedAt = null;
      this.runFinishedAt = null;
      this.effectiveContextRequest += 1;
      this.effectiveContext = null;
      const id = this.selectedConversationId;
      await selectBranch(id, branchId);
      const detail = await fetchConversation(id);
      if (this.selectedConversationId !== id) return;
      this.conversationDetail = detail;
      void this.loadEffectiveContext(id, detail.conversation.selected_branch_id);
      const branchRun = await latestRun(id);
      if (this.selectedConversationId !== id || !this.conversationDetail) return;
      if (branchRun) {
        this.activeRun = branchRun;
        this.selectedConnectionId = branchRun.model_connection_id;
        this.selectedModelId = branchRun.model_id;
        this.rememberThinkingLevel(branchRun.model_connection_id, branchRun.model_id, branchRun.thinking_level);
        this.liveText = branchRun.partial_text;
        this.liveReasoning = branchRun.partial_reasoning;
        if (!terminalStatuses.includes(branchRun.status)) {
          this.runStartedAt = branchRun.created_at_ms;
          void this.monitorRun(branchRun);
        } else {
          this.runFinishedAt = branchRun.updated_at_ms;
          if (branchRun.status === 'interrupted') {
            void this.replayRunWidgets(branchRun.id);
          }
        }
      } else {
        this.applySavedDefault(true);
      }
      await tick();
      this.scrollToLatest();
    } catch (cause) {
      this.fail(cause);
    }
  }

  setConversationGenerating(id: string, generating: boolean) {
    this.conversations = this.conversations.map(item =>
      item.id === id ? { ...item, generating } : item
    );
  }

  markRunTerminal(runId: string, status: Run['status'], cursor: number, error = '') {
    if (!this.activeRun || this.activeRun.id !== runId) return;
    this.flushLiveText();
    this.activeRun = { ...this.activeRun, status, last_sequence: cursor };
    this.runFinishedAt = Date.now();
    this.setConversationGenerating(this.activeRun.conversation_id, false);
    // A finished run is no longer waiting for an answer.
    this.dropQuestionsForRun(runId);
    if (error) this.runError = error;
  }

  async reconcileRun(run: Run): Promise<boolean> {
    const latest = await latestRun(run.conversation_id).catch(() => null);
    if (!latest || latest.id !== run.id) return false;
    if (terminalStatuses.includes(latest.status)) {
      const error = latest.status === 'failed' && !this.runError ? 'The response failed.' : '';
      this.markRunTerminal(run.id, latest.status, latest.last_sequence, error);
      return true;
    }
    if (this.activeRun?.id === run.id) {
      this.activeRun = { ...this.activeRun, status: latest.status, last_sequence: latest.last_sequence };
    }
    return false;
  }

  async monitorRun(run: Run) {
    if (this.monitorControllers.has(run.id)) return;
    this.toolActivity = '';
    if (this.runStartedAt === null) this.runStartedAt = run.created_at_ms;
    this.runFinishedAt = null;
    this.setConversationGenerating(run.conversation_id, true);
    void this.loadConversationList();
    let cursor = run.last_sequence;
    let attempts = 0;
    while (this.activeRun?.id === run.id && this.activeRun && !terminalStatuses.includes(this.activeRun.status)) {
      const controller = new AbortController();
      this.monitorControllers.set(run.id, controller);
      try {
        const received = await streamRunEvents(run.id, cursor, controller.signal, item => {
          if (this.activeRun?.id !== run.id) return;
          cursor = item.sequence;
          if (item.event.type === 'completed') {
            this.markRunTerminal(run.id, 'completed', cursor);
          } else if (item.event.type === 'cancelled') {
            this.markRunTerminal(run.id, 'cancelled', cursor);
          } else if (item.event.type === 'failed') {
            this.markRunTerminal(run.id, 'failed', cursor, item.event.message);
          } else if (item.event.type === 'interrupted') {
            this.markRunTerminal(run.id, 'interrupted', cursor);
          } else if (item.event.type === 'usage') {
            this.usage = { input: item.event.input_tokens, output: item.event.output_tokens };
            this.activeRun = { ...this.activeRun!, last_sequence: cursor };
          } else if (item.event.type === 'tool_activity') {
            this.toolActivity = item.event.label;
            this.workEvents = [...this.workEvents, {
              phase: item.event.phase,
              label: item.event.label,
              at_ms: Math.max(0, Date.now() - (this.runStartedAt ?? Date.now())),
              aspect_id: typeof item.event.aspect_id === 'string' ? item.event.aspect_id : null
            }];
            this.activeRun = { ...this.activeRun!, last_sequence: cursor };
          } else if (item.event.type === 'tool_calls_ready') {
            this.activeRun = { ...this.activeRun!, last_sequence: cursor };
          } else if (item.event.type === 'question_ready') {
            // The run is waiting for the owner. The card is
            // shown from the event, so a reconnecting client catches up from
            // the replayed stream.
            this.pendingQuestions = {
              ...this.pendingQuestions,
              [item.event.question_id]: {
                id: item.event.question_id,
                run_id: run.id,
                conversation_id: item.event.conversation_id,
                questions: item.event.questions.map(question => ({ ...question, options: question.options ?? [] })),
                created_at_ms: Date.now()
              }
            };
            this.activeRun = { ...this.activeRun!, last_sequence: cursor };
          } else if (item.event.type === 'widget_ready') {
            const widget = liveWidgetPart(item.event as unknown as Record<string, unknown>);
            if (widget && !this.liveWidgetIds.has(widget.widget_id)) {
              this.liveWidgetIds.add(widget.widget_id);
              this.liveWidgets = [...this.liveWidgets, widget].slice(0, MAX_MESSAGE_WIDGETS);
            }
            this.activeRun = { ...this.activeRun!, last_sequence: cursor };
          } else {
            if (item.event.type === 'text_delta') this.bufferedText += item.event.text;
            if (item.event.type === 'reasoning_delta') this.bufferedReasoning += item.event.text;
            if (this.messageListElement) {
              this.autoFollowOutput = this.messageListElement.scrollHeight - this.messageListElement.scrollTop - this.messageListElement.clientHeight < 80;
            }
            if (!this.renderScheduled) {
              this.renderScheduled = true;
              requestAnimationFrame(() => this.flushLiveText());
            }
            this.activeRun = { ...this.activeRun!, last_sequence: cursor };
          }
        });
        // A completed stream attempt resets the consecutive-failure count;
        // failures accumulate across loop iterations until the limit.
        attempts = 0;
        if (!received && await this.reconcileRun(run)) break;
        if (!received) await new Promise(resolve => setTimeout(resolve, 250));
      } catch (cause) {
        if (controller.signal.aborted) return;
        attempts += 1;
        if (attempts > 8) {
          this.runError = this.message(cause);
          this.markRunTerminal(run.id, 'interrupted', cursor);
        } else {
          await new Promise(resolve => setTimeout(resolve, 400));
        }
      } finally {
        if (this.monitorControllers.get(run.id) === controller) this.monitorControllers.delete(run.id);
      }
    }
    this.setConversationGenerating(run.conversation_id, false);
    await this.loadConversationList();
    if (this.selectedConversationId === run.conversation_id) {
      await this.refreshCurrentConversation();
      await tick();
      this.scrollToLatest();
    }
  }

  flushLiveText() {
    const shouldFollow = this.autoFollowOutput;
    if (this.bufferedText) {
      this.liveText += this.bufferedText;
      this.bufferedText = '';
    }
    if (this.bufferedReasoning) {
      this.liveReasoning += this.bufferedReasoning;
      this.bufferedReasoning = '';
    }
    this.renderScheduled = false;
    if (shouldFollow) void tick().then(() => this.scrollToLatest());
    this.autoFollowOutput = true;
  }

  scrollToLatest() {
    if (!this.messageListElement) return;
    this.messageListElement.scrollTop = this.messageListElement.scrollHeight;
    this.showJumpToLatest = false;
  }

  handleMessageScroll() {
    if (!this.messageListElement) return;
    const distance = this.messageListElement.scrollHeight - this.messageListElement.scrollTop - this.messageListElement.clientHeight;
    this.showJumpToLatest = distance > 120;
    this.autoFollowOutput = distance < 80;
  }

  async stopGeneration() {
    if (!this.activeRun) return;
    this.stopping = true;
    try {
      const run = await cancelRun(this.activeRun.id);
      this.activeRun = run;
      this.runFinishedAt = Date.now();
      this.setConversationGenerating(run.conversation_id, false);
      this.dropQuestionsForRun(run.id);
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.stopping = false;
    }
  }

  /**
   * Answer a pending question set and let the run continue.
   *
   * The answers travel to the run as its tool result, so the transcript keeps
   * only the agent's own messages.
   */
  questionErrorFor(questionId: string): string {
    return this.questionErrors[questionId] ?? '';
  }

  async answerQuestion(
    questionId: string,
    answers: QuestionAnswer[]
  ): Promise<QuestionAnswerResult | null> {
    this.questionBusy = questionId;
    this.questionErrors = { ...this.questionErrors, [questionId]: '' };
    try {
      const result = await answerQuestionApi(questionId, answers);
      const next = { ...this.pendingQuestions };
      delete next[questionId];
      this.pendingQuestions = next;
      return result;
    } catch (cause) {
      const message = cause instanceof Error ? cause.message : 'The answer could not be sent.';
      this.questionErrors = { ...this.questionErrors, [questionId]: message };
      toasts.error(message);
      return null;
    } finally {
      this.questionBusy = '';
    }
  }

  /** Forget the questions of one run. A finished run is no longer waiting. */
  dropQuestionsForRun(runId: string): void {
    const next: Record<string, QuestionSet> = {};
    let changed = false;
    for (const [id, set] of Object.entries(this.pendingQuestions)) {
      if (set.run_id === runId) {
        changed = true;
        continue;
      }
      next[id] = set;
    }
    if (changed) this.pendingQuestions = next;
  }

  /**
   * Load the pending questions of a conversation. A reload that missed the
   * live event still finds the card the run is waiting on.
   */
  async loadPendingQuestions(conversationId: string): Promise<void> {
    const sets = await fetchConversationQuestions(conversationId).catch(() => [] as QuestionSet[]);
    const next = { ...this.pendingQuestions };
    let changed = false;
    for (const set of sets) {
      // The server omits an empty options list, so a free-form question
      // arrives without the key the card reads. The live-event path
      // normalizes it too, so both paths hand the card the same shape.
      next[set.id] = {
        ...set,
        questions: (set.questions ?? []).map(question => ({
          ...question,
          options: question.options ?? []
        }))
      };
      changed = true;
    }
    if (changed) this.pendingQuestions = next;
  }

  messageContent(contentJson: string) {
    try {
      const parts = JSON.parse(contentJson) as Array<{ text?: string }>;
      return parts.map(part => part.text ?? '').join('');
    } catch {
      return '';
    }
  }

  messageMemories(contentJson: string): MemorySourceRef[] {
    return parseMemorySources(contentJson);
  }

  messageGaps(contentJson: string): string[] {
    return parseMessageGaps(contentJson);
  }

  messageIncomplete(contentJson: string): { code: string; message: string } | null {
    return parseMessageIncomplete(contentJson);
  }

  messageResearchBundles(contentJson: string): ResearchBundlePart[] {
    return parseMessageResearchBundles(contentJson);
  }

  messageTools(contentJson: string) {
    try {
      return (JSON.parse(contentJson) as Array<{ type?: string; name?: string }>)
        .filter(part => part.type === 'tool' && part.name)
        .map(part => part.name!);
    } catch {
      return [];
    }
  }

  openDocumentViewer(input: { attachmentId: string; name: string; page: number | null }): void {
    if (!this.documentViewer && typeof document !== 'undefined' && document.activeElement instanceof HTMLElement) {
      this.documentViewerFocusReturn = document.activeElement;
    }
    this.documentViewer = { ...input };
  }

  closeDocumentViewer(): void {
    this.documentViewer = null;
    const target = this.documentViewerFocusReturn;
    this.documentViewerFocusReturn = null;
    if (target?.isConnected) {
      requestAnimationFrame(() => {
        if (target.isConnected) target.focus();
      });
    }
  }

  messageAttachments(contentJson: string) {
    try {
      return (JSON.parse(contentJson) as Array<{ type?: string; attachment_id?: string; name?: string; media_type?: string }>)
        .filter(part => part.type === 'attachment' && part.attachment_id)
        .map(part => ({ attachment_id: part.attachment_id!, name: part.name, media_type: part.media_type }));
    } catch {
      return [];
    }
  }

  /**
   * Every attachment reference in one message, including a generated research
   * PDF (`research_paper`). The store's branch manifest uses the same two part
   * types, so citation aliases `A1..An` match exactly.
   */
  messageAttachmentReferences(contentJson: string) {
    try {
      return (JSON.parse(contentJson) as Array<{ type?: string; attachment_id?: string; name?: string; media_type?: string }>)
        .filter(part => (part.type === 'attachment' || part.type === 'research_paper') && part.attachment_id)
        .map(part => ({ attachment_id: part.attachment_id!, name: part.name, media_type: part.media_type }));
    } catch {
      return [];
    }
  }

  /** Retry local extraction for one pending attachment. */
  async retryAttachmentExtraction(id: string) {
    try {
      const result = await extractAttachmentApi(id);
      this.pendingAttachments = this.pendingAttachments.map(item =>
        item.id === id ? { ...item, extraction: result.extraction } : item
      );
      this.persistPendingAttachments();
    } catch (cause) {
      toasts.error(this.message(cause));
    }
  }

  /** The additive `attachment_usage` part written at assistant commit. */
  messageAttachmentUsage(contentJson: string): AttachmentUsage | null {
    let parts: Array<{ type?: string; files?: Array<Record<string, unknown>> }>;
    try {
      parts = JSON.parse(contentJson) as typeof parts;
    } catch {
      return null;
    }
    const part = parts.find(item => item.type === 'attachment_usage');
    if (!part || !Array.isArray(part.files)) return null;
    const files = part.files
      .filter(file => typeof file.alias === 'string' && typeof file.attachment_id === 'string')
      .slice(0, 8)
      .map(file => ({
        alias: String(file.alias),
        attachment_id: String(file.attachment_id),
        name: typeof file.name === 'string' ? file.name : 'attachment',
        page_start: typeof file.page_start === 'number' && file.page_start >= 1 ? Math.floor(file.page_start) : null,
        page_end: typeof file.page_end === 'number' && file.page_end >= 1 ? Math.floor(file.page_end) : null
      }));
    return files.length ? { files } : null;
  }

  messageWork(contentJson: string) {
    try {
      const work = (JSON.parse(contentJson) as Array<{
        type?: string;
        duration_ms?: number;
        reasoning?: string;
        reasoning_truncated?: boolean;
        events?: Array<{ phase?: string; label?: string; at_ms?: number; aspect_id?: string | null }>;
        events_truncated?: boolean;
      }>).find(part => part.type === 'work');
      if (!work) return null;
      return {
        duration_ms: work.duration_ms ?? 0,
        reasoning: work.reasoning ?? '',
        reasoning_truncated: work.reasoning_truncated ?? false,
        events: (work.events ?? []).map(event => ({
          phase: event.phase ?? '',
          label: event.label ?? '',
          at_ms: event.at_ms ?? 0,
          aspect_id: typeof event.aspect_id === 'string' ? event.aspect_id : null
        })),
        events_truncated: work.events_truncated ?? false
      };
    } catch {
      return null;
    }
  }

  workEventsByAspect(events: WorkEvent[]) {
    return groupWorkEventsByAspect(events);
  }

  /** The bounded result part, if this message carries one. */
  messageCodingResult(contentJson: string): CodingResultPart | null {
    return codingResultFromContent(contentJson);
  }

  /**
   * Every visible artifact part in a message. Removed artifacts
   * stay hidden for the session without a conversation reload.
   */
  messageCodingArtifacts(contentJson: string): CodingArtifactPart[] {
    return codingArtifactsFromContent(contentJson).filter(
      part => !this.hiddenCodingArtifactIds.includes(part.artifact_id)
    );
  }

  /**
   * Every `document` part in a message. The parser drops a
   * malformed part and bounds every field; the card renders plain text only.
   */
  messageDocuments(contentJson: string): DocumentPart[] {
    return documentsFromContent(contentJson);
  }

  /**
   * The loopback sandbox origin that serves preview grants. The app never
   * guesses a port: absent or non-loopback values disable preview.
   */
  get codingPreviewOrigin(): string {
    return normalizePreviewOrigin(this.codingRuntime?.preview_origin ?? '');
  }

  /** Request a fresh one-hour preview grant for one artifact. */
  async requestCodingArtifactPreview(artifactId: string): Promise<CodingPreviewGrant> {
    const grant = parsePreviewGrant(await fetchCodingArtifactPreview(artifactId));
    if (!grant) throw new Error('The preview link could not be read.');
    return grant;
  }

  /**
   * Remove one card from chat. The Library asset and its bytes
   * remain; a 404 means the row is already gone, which is the same outcome.
   */
  async removeCodingArtifact(artifactId: string): Promise<boolean> {
    try {
      await removeCodingArtifactApi(artifactId);
    } catch (cause) {
      if (!(cause instanceof ApiRequestError && cause.status === 404)) {
        toasts.error(this.message(cause));
        return false;
      }
    }
    if (!this.hiddenCodingArtifactIds.includes(artifactId)) {
      this.hiddenCodingArtifactIds = [...this.hiddenCodingArtifactIds, artifactId];
    }
    toasts.success('Removed from chat. The Library copy is unchanged.');
    return true;
  }

  /**
   * Prefill the composer and leave the owner to finish the
   * instruction. The next build reuses the conversation workspace.
   */
  async continueEditingCodingArtifact(artifact: CodingArtifactPart): Promise<void> {
    const prompt = codingArtifactContinuePrompt(artifact.title);
    this.editingMessageId = '';
    this.editDraftBackup = null;
    this.messageDraft = prompt;
    this.draftOwnerId = this.selectedConversationId;
    await tick();
    const input = document.getElementById('message-draft') as HTMLTextAreaElement | null;
    input?.focus();
    input?.setSelectionRange(prompt.length, prompt.length);
  }

  messageResearchPaper(contentJson: string) {
    type RawResearchPaper = {
      type?: string;
      attachment_id?: string;
      name?: string;
      bytes?: number;
      title?: string;
      cited_sources?: number;
      source_count?: number;
      verification?: 'verified' | 'draft';
      audit?: ResearchAudit | null;
      exports?: unknown;
    };
    try {
      const paper = (JSON.parse(contentJson) as RawResearchPaper[])
        .find(part => part.type === 'research_paper' && part.attachment_id);
      if (!paper) return null;
      const exports = Array.isArray(paper.exports)
        ? paper.exports.flatMap((raw): ResearchPaperExport[] => {
            if (!raw || typeof raw !== 'object') return [];
            const item = raw as {
              format?: unknown;
              attachment_id?: unknown;
              name?: unknown;
              media_type?: unknown;
              bytes?: unknown;
            };
            const attachmentId = typeof item.attachment_id === 'string' ? item.attachment_id : '';
            const name = typeof item.name === 'string' ? item.name : '';
            if (!attachmentId || !name) return [];
            const format = typeof item.format === 'string' && item.format.trim()
              ? item.format.trim().slice(0, 32)
              : 'file';
            const bytes = typeof item.bytes === 'number' && Number.isFinite(item.bytes) && item.bytes >= 0
              ? Math.floor(item.bytes)
              : 0;
            return [{
              format,
              attachment_id: attachmentId,
              name,
              ...(typeof item.media_type === 'string' ? { media_type: item.media_type } : {}),
              bytes
            }];
          }).slice(0, 8)
        : [];
      return {
        attachment_id: paper.attachment_id!,
        name: paper.name ?? 'research-report.pdf',
        bytes: paper.bytes ?? 0,
        title: paper.title ?? 'Research report',
        cited_sources: paper.cited_sources ?? 0,
        source_count: paper.source_count ?? 0,
        verification: paper.verification ?? 'draft',
        audit: paper.audit ?? null,
        exports
      };
    } catch {
      return null;
    }
  }

  composerKey(event: KeyboardEvent) {
    if (event.key === 'Enter' && !event.shiftKey && !event.isComposing && !this.isGenerating) {
      event.preventDefault();
      (event.currentTarget as HTMLTextAreaElement).form?.requestSubmit();
    }
  }

  renderMessage(source: string, attachments: CitationAttachment[] = []) {
    return renderMarkdown(rewriteAttachmentCitations(source, attachments), this.webEvidence);
  }

  get liveMarkdown(): string {
    return renderMarkdown(this.liveText, this.webEvidence);
  }

  async copyCode(event: MouseEvent) {
    const button = (event.target as HTMLElement).closest<HTMLButtonElement>('button[data-copy-code]');
    if (!button) return;
    const code = button.closest('.code-block')?.querySelector('pre code')?.textContent ?? '';
    await this.copyMessage(code);
    button.textContent = 'Copied';
    setTimeout(() => { button.textContent = 'Copy code'; }, 1400);
  }

  /**
   * Insert text into the composer at the caret; never sends. `append` keeps an
   * existing draft and separates the insertion with two newlines.
   */
  insertWidgetText(text: string, options: { append?: boolean } = {}) {
    const value = text;
    if (!value.trim()) return;
    const element = typeof document === 'undefined'
      ? null
      : document.getElementById('message-draft') as HTMLTextAreaElement | null;
    const focused = element !== null && document.activeElement === element;
    const appendAtEnd = options.append === true;
    const start = appendAtEnd
      ? this.messageDraft.length
      : focused ? (element.selectionStart ?? this.messageDraft.length) : this.messageDraft.length;
    const end = appendAtEnd ? start : focused ? (element.selectionEnd ?? start) : start;
    const insertion = appendAtEnd && this.messageDraft.trim() ? `\n\n${value}` : value;
    const next = `${this.messageDraft.slice(0, start)}${insertion}${this.messageDraft.slice(end)}`;
    const caret = start + insertion.length;
    this.messageDraft = next;
    this.saveDraftValue(next);
    afterFrame(() => {
      if (!element) return;
      element.focus();
      element.setSelectionRange(caret, caret);
    });
  }

  /**
   * Confirm and send text produced by a widget action. The confirmation shows
   * the exact text plus the conversation and model; nothing starts a run before
   * the owner confirms.
   */
  async sendWidgetText(text: string, focusTarget?: HTMLElement | null): Promise<boolean> {
    const value = text;
    if (!value.trim()) return false;
    const ownerId = this.selectedConversationId;
    if (!this.online || !ownerId || !this.selectedConnectionId || !this.selectedModelId || this.isGenerating || this.submissionInFlight || this.editingMessageId) {
      toasts.error('This widget message cannot be sent right now.');
      afterFrame(() => focusTarget?.focus());
      return false;
    }
    if (this.maxMessageBytes > 0 && new TextEncoder().encode(splitDeepResearchMention(value).content).byteLength > this.maxMessageBytes) {
      this.runError = 'That message is longer than the limit.';
      afterFrame(() => focusTarget?.focus());
      return false;
    }
    const conversationTitle = this.conversationDetail?.conversation.title
      ?? this.conversations.find(item => item.id === ownerId)?.title
      ?? 'this conversation';
    const model = this.selectedModelId || 'no model';
    const previousDraft = this.messageDraft;
    const previousDraftOwner = this.draftOwnerId;
    const replacesDraft = previousDraft.trim().length > 0;
    const replacementNote = replacesDraft ? '\n\nThis replaces the draft already in the composer.' : '';
    let confirmed = false;
    try {
      confirmed = await confirmDialog.ask({
        title: 'Send widget message',
        message: `Send to “${conversationTitle}” using ${model}?${replacementNote}\n\n${value}`,
        confirmLabel: 'Send message',
        cancelLabel: 'Cancel'
      });
    } catch {
      confirmed = false;
    }
    if (!confirmed) {
      afterFrame(() => focusTarget?.focus());
      return false;
    }
    // The owner can move to another chat while the confirmation is open; a
    // widget message must never overwrite the new chat's draft or send there.
    if (this.selectedConversationId !== ownerId) {
      toasts.info('The conversation changed, so the widget message was not sent.');
      afterFrame(() => focusTarget?.focus());
      return false;
    }
    this.messageDraft = value;
    this.draftOwnerId = ownerId;
    const sent = await this.sendMessage();
    if (sent === false) {
      // Restore whatever the owner had typed; a failed widget message did not
      // replace it.
      if (this.selectedConversationId === ownerId && this.messageDraft === value) {
        this.messageDraft = previousDraft;
        this.draftOwnerId = previousDraftOwner;
      }
      afterFrame(() => focusTarget?.focus());
      return false;
    }
    return true;
  }


  widgetSnapshot(messageId: string, widgetId: string, specSha256: string): WidgetSnapshot | null {
    const snapshot = this.widgetSnapshots[`${messageId}:${widgetId}`];
    return snapshot && snapshot.spec_sha256 === specSha256 ? snapshot : null;
  }

  /** Attachment parts referenced anywhere in the selected branch, deduplicated. */
  branchAttachments(): Array<{ attachment_id: string; name?: string; media_type?: string }> {
    const seen = new Set<string>();
    const result: Array<{ attachment_id: string; name?: string; media_type?: string }> = [];
    for (const message of this.conversationDetail?.messages ?? []) {
      for (const attachment of this.messageAttachmentReferences(message.content_json)) {
        if (seen.has(attachment.attachment_id)) continue;
        seen.add(attachment.attachment_id);
        result.push(attachment);
      }
    }
    return result;
  }

  /** Deduplicated, non-fatal snapshot write for a committed query chart. */
  async writeWidgetSnapshot(
    messageId: string,
    input: WidgetSnapshotInput,
    retryOptions: SnapshotWriteRetryOptions = {}
  ): Promise<void> {
    const key = `${messageId}:${input.widget_id}:${input.spec_sha256}`;
    if (this.snapshotWrites.has(key)) return;
    this.snapshotWrites.add(key);
    const outcome = await retrySnapshotWrite(
      () => writeWidgetSnapshotApi(messageId, input),
      retryOptions
    );
    if (outcome.ok) {
      const snapshot: WidgetSnapshot = {
        ...input,
        message_id: messageId,
        computed_at_ms: Date.now()
      };
      this.widgetSnapshots = {
        ...this.widgetSnapshots,
        [`${messageId}:${input.widget_id}`]: snapshot
      };
      return;
    }
    // The chart still renders from the computed rows. Removing the key lets a
    // later mount retry instead of suppressing this widget forever.
    this.snapshotWrites.delete(key);
    if (import.meta.env.DEV) {
      console.debug(
        '[widget snapshot]',
        messageId.slice(0, 64),
        input.widget_id.slice(0, 32),
        snapshotWriteStatusClass(outcome.error)
      );
    }
  }

  /** Copy text keeps prose and compact chart summaries, never chart JSON. */
  messageCopyText(source: string, attachments: Array<{ attachment_id?: string; id?: string; name?: string }> = []) {
    return parseMessageCopyText(source, attachments);
  }

  /** Citation scanning sees prose only, never chart payloads. */
  messageSourceText(source: string) {
    return parseMessageSourceText(source);
  }

  async copyMessage(value: string) {
    try {
      await navigator.clipboard.writeText(value);
      toasts.success('Copied to clipboard.');
    } catch {
      toasts.error('Clipboard access is unavailable in this browser.');
    }
  }

  saveDraft(event: Event) {
    this.saveDraftValue((event.currentTarget as HTMLTextAreaElement).value);
  }

  saveDraftValue(content: string) {
    const id = this.selectedConversationId;
    // The text belongs to this conversation from here on, even when there is
    // no conversation to store it under yet: a chat that is still loading
    // must not eat what the owner typed into it.
    this.draftOwnerId = id;
    if (!id) return;
    this.store(`eggui.draft.${id}`, content);
    if (this.draftSaveTimer) clearTimeout(this.draftSaveTimer);
    this.draftSaveTimer = setTimeout(() => { void saveDraftApi(id, content).catch(() => {}); }, 300);
  }

  async downloadExport() {
    try {
      const bundle = await exportBundle();
      const url = URL.createObjectURL(new Blob([JSON.stringify(bundle, null, 2)], { type: 'application/json' }));
      const link = document.createElement('a');
      link.href = url;
      link.download = `eggui-export-${new Date().toISOString().slice(0, 10)}.json`;
      link.click();
      URL.revokeObjectURL(url);
      toasts.success('Conversation export downloaded.');
    } catch (cause) {
      this.fail(cause);
    }
  }

  selectImportFile(event: Event) {
    this.importPreview = '';
    this.importBundleDraft = null;
    this.importPreviewMode = null;
    this.importFile = (event.currentTarget as HTMLInputElement).files?.[0] ?? null;
  }

  /** Change the import mode, invalidating any validation done under the old one. */
  setImportMode(mode: 'merge' | 'replace') {
    if (this.importing || mode === this.importMode) return;
    this.importMode = mode;
    this.importBundleDraft = null;
    this.importPreview = '';
    this.importPreviewMode = null;
  }

  async preflightImport(event: SubmitEvent) {
    event.preventDefault();
    if (!this.importFile) return;
    if (this.importFile.size > 32 * 1024 * 1024) {
      toasts.error('Import files are limited to 32 MiB.');
      return;
    }
    const mode = this.importMode;
    try {
      const bundle = JSON.parse(await this.importFile.text()) as PortableBundle;
      const result = await importBundle(bundle, mode, true);
      if (this.importMode !== mode) {
        // The owner picked another mode while validation was in flight; the
        // preview belongs to the old mode and must be validated again.
        this.importBundleDraft = null;
        this.importPreview = '';
        this.importPreviewMode = null;
        return;
      }
      this.importBundleDraft = bundle;
      this.importPreviewMode = mode;
      const p = result.preview;
      this.importPreview = `${p.conversations} conversations, ${p.branches} branches, ${p.messages} messages, ${p.runs} runs; ${p.existing_id_conflicts ?? 0} conversation ID conflicts will be remapped.${describeAgentImport(p)}`;
    } catch (cause) {
      this.fail(cause);
    }
  }

  async applyImport() {
    if (!this.importBundleDraft || this.importing) return;
    if (this.importPreviewMode !== this.importMode) return;
    // One captured mode drives the confirmation, the request and the
    // post-import clearing even if the mode state changes while in flight.
    const mode = this.importMode;
    const bundle = this.importBundleDraft;
    if (mode === 'replace') {
      const yes = await confirmDialog.ask({
        title: 'Replace local conversations?',
        message: 'This import removes the existing conversations in this local data directory before applying the archive. Export a backup first if you need the current history.',
        confirmLabel: 'Replace conversations',
        danger: true
      });
      if (!yes || !this.importBundleDraft) return;
    }
    this.importing = true;
    try {
      await importBundle(bundle, mode, false);
      this.importBundleDraft = null;
      this.importPreviewMode = null;
      this.importPreview = 'Import complete. Existing records were preserved according to the selected mode.';
      if (mode === 'replace') {
        this.clearConversation();
        document.title = 'Settings · EggUI';
      }
      await Promise.all([this.loadConversationList(), this.loadFolders()]);
      void this.loadMemories();
      void this.loadMemoryStatus();
      toasts.success('Import complete.');
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.importing = false;
    }
  }

  applySavedDefault(force = false) {
    if (!force && this.selectedConnectionId) return;
    const separator = this.defaultModel.indexOf(':');
    if (separator <= 0) return;
    const connectionId = this.defaultModel.slice(0, separator);
    const modelId = this.defaultModel.slice(separator + 1);
    if (!modelId || !this.connections.some(item => item.id === connectionId)) return;
    this.selectedConnectionId = connectionId;
    this.selectedModelId = modelId;
  }

  chooseDefault(connection: Connection, model: Model) {
    this.selectedConnectionId = connection.id;
    this.selectedModelId = model.id;
    this.defaultModel = `${connection.id}:${model.id}`;
    this.store('eggui.defaultModel', this.defaultModel);
    toasts.success(`${model.id} is now your default model.`);
  }

  toggleFavorite(connection: Connection, model: Model) {
    const key = `${connection.id}:${model.id}`;
    this.favoriteModels = this.favoriteModels.includes(key)
      ? this.favoriteModels.filter(item => item !== key)
      : [...this.favoriteModels, key];
    this.store('eggui.favoriteModels', JSON.stringify(this.favoriteModels));
  }

  openConnectionEditor(connection?: Connection) {
    this.rememberFocus();
    this.connectionEditorId = connection?.id ?? '';
    this.connectionHasCredentials = connection?.authentication_configured ?? false;
    this.connectionError = '';
    this.connectionForm = connection
      ? {
          name: connection.name,
          base_url: connection.base_url,
          models_url: connection.models_url ?? '',
          api_key_env: '',
          api_key: '',
          clear_credentials: false,
          send_opencode_session: connection.send_opencode_session
        }
      : emptyConnectionForm();
    this.connectionEditorOpen = true;
  }

  closeConnectionEditor() {
    if (this.connectionSaving) return;
    this.connectionEditorOpen = false;
    this.connectionError = '';
    this.restoreFocus();
  }

  applyProviderPreset(preset: ProviderPreset) {
    if (preset === 'ollama') {
      this.connectionForm = { ...this.connectionForm, name: this.connectionForm.name || 'Ollama', base_url: 'http://127.0.0.1:11434/v1', models_url: '', send_opencode_session: false };
    } else if (preset === 'lmstudio') {
      this.connectionForm = { ...this.connectionForm, name: this.connectionForm.name || 'LM Studio', base_url: 'http://127.0.0.1:1234/v1', models_url: '', send_opencode_session: false };
    } else if (preset === 'opencode') {
      this.connectionForm = {
        ...this.connectionForm,
        name: this.connectionForm.name || 'OpenCode Go',
        base_url: 'https://opencode.ai/inference/go/openai/v1',
        models_url: 'https://opencode.ai/inference/go/v1/models',
        send_opencode_session: true
      };
    }
  }

  async saveConnection(event?: SubmitEvent) {
    event?.preventDefault();
    if (this.connectionSaving) return;
    this.connectionSaving = true;
    this.connectionError = '';
    try {
      if (this.connectionForm.api_key.trim() && !window.isSecureContext) {
        throw new Error('Use localhost or HTTPS before entering an API key. This page is using an unencrypted connection.');
      }
      const input = {
        name: this.connectionForm.name.trim(),
        base_url: this.connectionForm.base_url.trim(),
        ...(this.connectionForm.models_url.trim() ? { models_url: this.connectionForm.models_url.trim() } : {}),
        ...(this.connectionEditorId && !this.connectionForm.models_url.trim() ? { clear_models_url: true } : {}),
        ...(this.connectionForm.api_key_env.trim() ? { api_key_env: this.connectionForm.api_key_env.trim() } : {}),
        ...(this.connectionForm.api_key.trim() ? { api_key: this.connectionForm.api_key.trim() } : {}),
        ...(this.connectionForm.clear_credentials ? { clear_credentials: true } : {}),
        send_opencode_session: this.connectionForm.send_opencode_session
      };
      const saved = await saveConnection(input, this.connectionEditorId || undefined);
      await this.loadConnections();
      this.connectionEditorOpen = false;
      this.connectionEditorId = '';
      this.connectionHasCredentials = false;
      this.connectionForm = emptyConnectionForm();
      toasts.success(`${saved.name} saved.`);
    } catch (cause) {
      this.connectionError = this.message(cause);
    } finally {
      this.connectionSaving = false;
    }
  }

  async removeConnection(connection: Connection) {
    const yes = await confirmDialog.ask({
      title: 'Remove connection?',
      message: `Remove “${connection.name}”? Saved credentials for this connection will also be removed. Conversations are not deleted.`,
      confirmLabel: 'Remove connection',
      danger: true
    });
    if (!yes) return;
    try {
      await deleteConnection(connection.id);
      this.connections = this.connections.filter(item => item.id !== connection.id);
      delete this.modelsByConnection[connection.id];
      this.removeStorage(`eggui.models.${connection.id}`);
      if (this.selectedConnectionId === connection.id) {
        this.selectedConnectionId = '';
        this.selectedModelId = '';
      }
      toasts.success(`${connection.name} removed.`);
    } catch (cause) {
      this.fail(cause);
    }
  }

  async testConnection(connection: Connection) {
    // A check or model list that resolves after the connection was removed
    // must not recreate its cache/storage entry or toast a stale result.
    const known = this.connections.some(item => item.id === connection.id);
    const removed = () => known && !this.connections.some(item => item.id === connection.id);
    this.checkingId = connection.id;
    try {
      const result = await checkConnection(connection.id);
      if (removed()) return;
      const models = await fetchModels(connection.id);
      if (removed()) return;
      this.modelsByConnection[connection.id] = models;
      this.store(`eggui.models.${connection.id}`, JSON.stringify(models));
      toasts.success(`Connected. ${result.model_count} model${result.model_count === 1 ? '' : 's'} found.`);
    } catch (cause) {
      if (removed()) return;
      this.fail(cause);
    } finally {
      if (this.checkingId === connection.id) this.checkingId = '';
    }
  }

  selectConnection(connectionId: string) {
    this.selectedConnectionId = connectionId;
    this.selectedModelId = '';
    void this.loadModels(connectionId);
  }

  openSidebar() {
    this.rememberFocus();
    this.sidebarOpen = true;
  }

  closeSidebar() {
    this.sidebarOpen = false;
    this.restoreFocus();
  }

  openCommand() {
    this.rememberFocus();
    this.commandOpen = true;
  }

  closeCommand() {
    this.commandOpen = false;
    this.restoreFocus();
  }

  openSearchDialog() {
    this.rememberFocus();
    this.searchDialogOpen = true;
  }

  closeSearchDialog() {
    this.searchDialogOpen = false;
    this.restoreFocus();
  }

  toggleContextPanel(panel: 'instructions' | 'sources' | 'details' | 'bot-context') {
    this.contextPanel = this.contextPanel === panel ? null : panel;
  }

  openSources() {
    if (!this.selectedConversationId) return;
    this.contextPanel = 'sources';
  }

  closeContextPanel() {
    this.contextPanel = null;
  }

  /** Expand or collapse the inline chat list under a project row. */
  toggleProjectChats(folderId: string) {
    const next = { ...this.projectChatLimits };
    if (next[folderId]) delete next[folderId];
    else next[folderId] = PROJECT_CHAT_PREVIEW;
    this.projectChatLimits = next;
  }

  showMoreProjectChats(folderId: string) {
    const next = { ...this.projectChatLimits };
    next[folderId] = (next[folderId] ?? PROJECT_CHAT_PREVIEW) + PROJECT_CHAT_STEP;
    this.projectChatLimits = next;
  }

  showLessProjectChats(folderId: string) {
    const next = { ...this.projectChatLimits };
    next[folderId] = PROJECT_CHAT_PREVIEW;
    this.projectChatLimits = next;
  }

  /** Reset the project home list and load its first page. */
  async openProjectHome(folderId: string) {
    this.projectHomeId = folderId;
    this.projectHomeChats = [];
    this.projectHomeExhausted = false;
    this.projectHomeError = '';
    this.projectHomeLoading = false;
    this.projectHomeRequest += 1;
    await this.loadMoreProjectChats();
  }

  /** Lazy-load the next project home page; safe to call from a scroll sentinel. */
  async loadMoreProjectChats() {
    const folderId = this.projectHomeId;
    if (!folderId || this.projectHomeLoading || this.projectHomeExhausted) return;
    const request = ++this.projectHomeRequest;
    this.projectHomeLoading = true;
    try {
      const page = await fetchConversationsInFolder(folderId, PROJECT_HOME_PAGE, this.projectHomeChats.length);
      if (request !== this.projectHomeRequest || folderId !== this.projectHomeId) return;
      const seen = new Set(this.projectHomeChats.map(item => item.id));
      this.projectHomeChats = [...this.projectHomeChats, ...page.filter(item => !seen.has(item.id))];
      if (page.length < PROJECT_HOME_PAGE) this.projectHomeExhausted = true;
    } catch (cause) {
      if (request === this.projectHomeRequest) this.projectHomeError = this.message(cause);
    } finally {
      if (request === this.projectHomeRequest) this.projectHomeLoading = false;
    }
  }

  /** Start and send the first message of a new project chat from the project home composer. */
  async startProjectChat(folderId: string, text: string) {
    const content = text.trim();
    if (!content || !this.canStartChat) return false;
    this.draftFolderId = folderId;
    this.clearConversation();
    this.messageDraft = content;
    await this.sendMessage();
    return Boolean(this.selectedConversationId);
  }

  private onDocumentClick = (event: MouseEvent) => {
    void this.copyCode(event);
  };

  private onGlobalKeydown = (event: KeyboardEvent) => {
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'k') {
      event.preventDefault();
      this.openCommand();
    }
  };

  private rememberFocus() {
    if (typeof document !== 'undefined' && document.activeElement instanceof HTMLElement) {
      this.focusReturn = document.activeElement;
    }
  }

  private restoreFocus() {
    const target = this.focusReturn;
    this.focusReturn = null;
    if (target) requestAnimationFrame(() => target.focus());
  }

  private entityList(value: string): string[] {
    return Array.from(new Set(
      value.split(/[,\n]/).map(item => item.trim()).filter(Boolean)
    )).slice(0, 32);
  }

  private fail(cause: unknown) {
    toasts.error(this.message(cause));
  }

  private message(cause: unknown): string {
    return cause instanceof Error ? cause.message : 'The request could not be completed.';
  }

  private readStorage(key: string): string | null {
    try { return localStorage.getItem(key); } catch { return null; }
  }

  private store(key: string, value: string) {
    try { localStorage.setItem(key, value); } catch { /* Preferences remain in memory. */ }
  }

  private removeStorage(key: string) {
    try { localStorage.removeItem(key); } catch { /* Nothing else to do. */ }
  }
}

export const app = new AppState();
