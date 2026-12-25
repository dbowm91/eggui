import { RECENT_LOAD_LIMIT } from './sidebar-preferences';
import type {
  ApiError,
  Health,
  Connection,
  ConnectionInput,
  ImageCapability,
  ThinkingCapability,
  Model,
  Conversation,
  Message,
  Branch,
  ConversationDetail,
  ConversationContext,
  ArchivedTranscript,
  SearchResult,
  MemoryMode,
  Folder,
  FolderPatch,
  Draft,
  WidgetSnapshotRow,
  WidgetSnapshot,
  WidgetSnapshotInput,
  AttachmentKind,
  AttachmentExtractionState,
  AttachmentExtraction,
  AttachmentSource,
  Attachment,
  AttachmentMeta,
  AttachmentStorage,
  AttachmentCapabilityValue,
  PluginSummary,
  PluginCsp,
  PluginToolUi,
  PluginToolAnnotations,
  PluginTool,
  PluginTools,
  PluginUiSession,
  PluginCallContent,
  PluginCallResult,
  PluginAddInput,
  PluginPatchInput,
  WidgetPart,
  WebEvidence,
  EggsearchProviderStatus,
  EggsearchStatus,
  WebSearchTier,
  CodingRuntimeState,
  CodingRuntimeIssue,
  CodingRuntimeStatus,
  CodingWorkspaceState,
  CodingWorkspace,
  CodingWorkspaceList,
  CodingWorkspaceFileKind,
  CodingWorkspaceFileEntry,
  CodingWorkspaceFiles,
  CodingWorkspaceFilesDeleteFailure,
  CodingWorkspaceFilesDeleteResult,
  CodingWorkspaceStorage,
  CodingWorkspaceProbeResult,
  CodingWorkspaceProbe,
  CodingWorkspaceSettings,
  CodingNetworkMode,
  CodingDelegationSettings,
  CodingImageStatus,
  CodingResultPart,
  CodingArtifactKind,
  CodingArtifactPart,
  DocumentFormat,
  DocumentPart,
  CodingPreviewGrant,
  ToolCategoryName,
  ToolCapabilityName,
  ToolSurfaceName,
  ToolRow,
  McpToolState,
  McpServerTool,
  McpServerSummary,
  McpPayload,
  McpReviewTool,
  McpReview,
  McpServerInput,
  McpServerPatch,
  ToolList,
  AppSettings,
  ScheduledTaskKind,
  ScheduledTaskState,
  ScheduledTaskTrigger,
  ScheduledTaskRunStatus,
  ScheduledTaskNotificationMode,
  ScheduledTask,
  ScheduledTaskRun,
  ScheduledTaskInput,
  ScheduledTaskPatch,
  NotificationRecord,
  BotState,
  BotOnboarding,
  BotWakeTrigger,
  BotWakeState,
  BotWakeRecord,
  BotCheckCondition,
  BotCheckState,
  BotCheckOutcome,
  BotCheckRun,
  BotCheck,
  BotCheckPatch,
  AgentKind,
  AgentLifetime,
  AgentState,
  AgentRecord,
  AgentGrantRecord,
  AgentAuditEntry,
  MemoryQuarantineItem,
  AgentMemoryEpisode,
  AgentMemorySummaryNode,
  AgentMemoryBundle,
  AgentPlaybook,
  NewAgentPlaybook,
  PlaybookAdmission,
  PlaybookEvidenceRef,
  PlaybookPromotionProposal,
  PlaybookRun,
  ActiveAgentGroup,
  AgentTreeNode,
  AgentDetail,
  AgentTeamLead,
  AgentTeamAgent,
  AgentTeamGroup,
  AgentTeam,
  AgentActivityEntry,
  BotCapabilitySummary,
  NewAgent,
  AgentPatch,
  TaskGroupState,
  TaskItemState,
  TaskGroupRecord,
  NewTaskGroup,
  TaskGroupPatch,
  TaskItemRecord,
  NewTaskItem,
  TaskItemPatch,
  AgentTaskEvent,
  TaskGroupRollup,
  TaskGroupDetail,
  AgentUsageRollup,
  AgentNoteRecord,
  BlackboardEntryRecord,
  OwnerQueueItem,
  OwnerLifecycleAction,
  OwnerLifecycleRequest,
  AgentMessageRecord,
  CutRequest,
  CutPlanRequest,
  CutDecisionRequest,
  AgentLifecycleResult,
  CreateAgentNote,
  UpdateAgentNote,
  CreateBlackboardEntry,
  UpdateBlackboardEntry,
  BotRecord,
  BotMemoryPolicy,
  BotMemoryEpisodesResponse,
  BotMemoryHarnessState,
  MemoryHarnessConfig,
  MemoryHarnessProfile,
  MemoryHarnessRun,
  MemoryHarnessLog,
  ResolvedBotMemoryProfile,
  NewMemoryHarnessProfile,
  NewMemoryHarnessRun,
  PatchBotMemoryHarness,
  AssignBotMemoryProfile,
  RetireMemoryHarnessProfileResult,
  BotContinuity,
  BotContextSectionName,
  BotContextSection,
  BotContextPreview,
  BotPatch,
  BotMcpAvailableTool,
  BotMcpToolGrant,
  BotMcpApproval,
  BotMcpAudit,
  BotMcpCapabilities,
  BotMcpExecution,
  CapabilityPolicy,
  CapabilityPolicyEntry,
  BotUsageDay,
  ResearchAudit,
  ResearchPaperExport,
  ResearchPaper,
  BundleClaim,
  BundleSource,
  BundleCoverage,
  ResearchBundlePart,
  WorkEvent,
  WorkTrace,
  MemoryScope,
  MemoryKind,
  MemorySensitivity,
  MemoryOrigin,
  MemoryStatus,
  MemorySupersededReason,
  MemoryEvidenceRole,
  MemoryJobState,
  MemoryJobCounts,
  MemoryMaintenanceCounts,
  MemoryStatusOverview,
  MemoryItem,
  MemoryListEntry,
  MemorySummaryRecord,
  MemorySummariesOverview,
  MemoryConsolidateResult,
  MemorySourceKind,
  MemorySourceScope,
  MemorySourceRef,
  MemoryInput,
  MemoryPatch,
  MemoryListQuery,
  MemoryClearResult,
  MemoryRebuildResult,
  PortableBundle,
  Run,
  GenerationEvent,
  ImportPreviewCounts,
  PatchConversation,
  QuestionOption,
  PendingQuestion,
  QuestionAnswer,
  QuestionSet,
  LatestMessage,
  ConversationMessage,
  MemoryProposal,
  MemoryProposalList,
  LibraryKind,
  LibraryOrigin,
  LibraryAsset,
  LibraryStorage,
  LibraryQuery,
  LibraryPurgeResult,
  LibraryTrashResult,
  PetRecord,
} from './client-api.generated';
export type * from './client-api.generated';

export type MemoryProposalWithExpiry = MemoryProposal & { expires_at_ms?: number; stale_reason?: string | null };
export type MemoryProposalListWithExpiry = MemoryProposalList & { proposals: MemoryProposalWithExpiry[] };
export type QuestionAnswerResult = { answered: boolean; wake_scheduled?: boolean };
export type BulkMemoryProposalRequest = { ids: string[]; confirm_protected?: boolean };



















export class ApiRequestError extends Error {
  readonly status: number;
  readonly code: string;
  /** Retry hint in milliseconds for a typed retryable error (for example a busy sandbox). */
  readonly retryAfterMs?: number;
  /** Structured server error data, preserved for batch conflict details. */
  readonly payload?: unknown;

  constructor(status: number, code: string, message: string, retryAfterMs?: number, payload?: unknown) {
    super(message);
    this.name = 'ApiRequestError';
    this.status = status;
    this.code = code;
    this.retryAfterMs = retryAfterMs;
    this.payload = payload;
  }
}


export async function health(baseUrl = ''): Promise<Health> {
  const response = await fetch(withApiBase(baseUrl, '/api/v1/healthz'), { headers: { Accept: 'application/json' } });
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
export async function importBundle(bundle: PortableBundle, mode: 'merge' | 'replace', dry_run: boolean): Promise<{ preview: ImportPreviewCounts; imported: boolean }> {
  return request('/api/v1/import', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ bundle, mode, dry_run }) });
}
/** The human-readable archive of one group. Markdown is for reading and JSON is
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
export async function conversationContext(id: string, branchId?: string): Promise<ConversationContext> {
  const clean = branchId?.trim();
  const query = clean ? `?branch_id=${encodeURIComponent(clean)}` : '';
  return request(`/api/v1/conversations/${encodeURIComponent(id)}/context${query}`);
}
export async function conversationArchived(id: string, branchId?: string): Promise<ArchivedTranscript> {
  const clean = branchId?.trim();
  const query = clean ? `?branch_id=${encodeURIComponent(clean)}` : '';
  return request(`/api/v1/conversations/${encodeURIComponent(id)}/archived${query}`);
}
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
export async function patchConversation(id: string, body: PatchConversation): Promise<ConversationDetail['conversation'] | undefined> {
  return request(`/api/v1/conversations/${encodeURIComponent(id)}`, { method: 'PATCH', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
}
export async function renameConversation(id: string, title: string): Promise<void> { await patchConversation(id, { title }); }
export async function deleteConversation(id: string, deleteDerivedMemories = false): Promise<void> {
  const query = `?delete_derived_memories=${deleteDerivedMemories ? 'true' : 'false'}`;
  return request(`/api/v1/conversations/${encodeURIComponent(id)}${query}`, { method: 'DELETE' });
}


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

/** The pending questions of one conversation. */
export async function conversationQuestions(conversationId: string): Promise<QuestionSet[]> {
  const response = await request<{ questions: QuestionSet[] }>(
    `/api/v1/conversations/${encodeURIComponent(conversationId)}/questions`
  );
  return response.questions ?? [];
}

/** Read one pending question set. */
export async function question(questionId: string): Promise<QuestionSet> {
  return request(`/api/v1/questions/${encodeURIComponent(questionId)}`);
}

/** Answer a pending question set and wake the run. */
export async function answerQuestion(questionId: string, answers: QuestionAnswer[]): Promise<QuestionAnswerResult> {
  return request(`/api/v1/questions/${encodeURIComponent(questionId)}/answer`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ answers })
  });
}

export async function latestRun(id: string): Promise<Run | null> { return request(`/api/v1/conversations/${encodeURIComponent(id)}/latest-run`); }

// All mutations stay JSON; no new raw-body route exists.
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
export async function getAgentPlaybooks(id: string, viewerAgentId: string): Promise<AgentPlaybook[]> {
  return request('/api/v1/agents/' + encodeURIComponent(id) + '/playbooks?viewer_agent_id=' + encodeURIComponent(viewerAgentId));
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
/** The extra lasts until the next local midnight, computed by the server. */
export async function tempIncreaseBot(id: string, extra: number): Promise<BotRecord> {
  return request(`/api/v1/bots/${encodeURIComponent(id)}/temp-increase`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ extra })
  });
}
/** Per-day usage history, newest first. */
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
 * Request a manual wake. The server may coalesce it into the one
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
/** Recent wake history, newest first. The server default is 20, max 100. */
export async function botWakes(id: string, limit?: number): Promise<BotWakeRecord[]> {
  const query = limit === undefined ? '' : `?limit=${encodeURIComponent(String(limit))}`;
  return request(`/api/v1/bots/${encodeURIComponent(id)}/wakes${query}`);
}
/** The checks the bot owns, in the server's order. */
export async function botChecks(id: string): Promise<BotCheck[]> {
  return request(`/api/v1/bots/${encodeURIComponent(id)}/checks`);
}
/** Update a check. The owner manages it; only the bot writes the script. */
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
/** Delete a check and its runs; the server answers 204. */
export async function deleteBotCheck(id: string, checkId: string): Promise<void> {
  await request(`/api/v1/bots/${encodeURIComponent(id)}/checks/${encodeURIComponent(checkId)}`, {
    method: 'DELETE'
  });
}
/**
 * Ask the server to run a check now. It answers 202 and the
 * checklist refresh is the source of truth, so the body is not parsed.
 */
export async function runBotCheck(id: string, checkId: string): Promise<void> {
  await requestAccepted(
    `/api/v1/bots/${encodeURIComponent(id)}/checks/${encodeURIComponent(checkId)}/run`
  );
}
/** Recent runs of a check, newest first. The server default is 20. */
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
export async function memoryHarnessProfiles(): Promise<MemoryHarnessProfile[]> {
  return request('/api/v1/memory/harness/profiles');
}
export async function botMemoryHarness(id: string): Promise<BotMemoryHarnessState> {
  return request('/api/v1/bots/' + encodeURIComponent(id) + '/memory-harness');
}
export async function patchBotMemoryHarness(
  id: string,
  patch: PatchBotMemoryHarness
): Promise<BotMemoryHarnessState> {
  return request('/api/v1/bots/' + encodeURIComponent(id) + '/memory-harness', {
    method: 'PATCH', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(patch)
  });
}
export async function botMemoryProfile(id: string): Promise<ResolvedBotMemoryProfile> {
  return request('/api/v1/bots/' + encodeURIComponent(id) + '/memory-profile');
}
export async function assignBotMemoryProfile(id: string, profileId: string): Promise<BotMemoryHarnessState> {
  const input: AssignBotMemoryProfile = { profile_id: profileId };
  return request('/api/v1/bots/' + encodeURIComponent(id) + '/memory-profile', {
    method: 'PATCH', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(input)
  });
}
export async function rollbackBotMemoryProfile(id: string): Promise<BotMemoryHarnessState> {
  return request('/api/v1/bots/' + encodeURIComponent(id) + '/memory-harness/rollback', { method: 'POST' });
}
export async function createMemoryHarnessProfile(
  input: NewMemoryHarnessProfile & { config: MemoryHarnessConfig }
): Promise<MemoryHarnessProfile> {
  return request('/api/v1/memory/harness/profiles', {
    method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(input)
  });
}
export async function retireMemoryHarnessProfile(id: string): Promise<RetireMemoryHarnessProfileResult> {
  return request('/api/v1/memory/harness/profiles/' + encodeURIComponent(id) + '/retire', { method: 'POST' });
}
export async function createMemoryHarnessRun(input: NewMemoryHarnessRun): Promise<MemoryHarnessRun> {
  return request('/api/v1/memory/harness/runs', {
    method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(input)
  });
}
export async function memoryHarnessRun(id: string): Promise<MemoryHarnessRun> {
  return request('/api/v1/memory/harness/runs/' + encodeURIComponent(id));
}
export async function botMemoryHarnessLog(id: string): Promise<MemoryHarnessLog> {
  return request('/api/v1/bots/' + encodeURIComponent(id) + '/memory-harness/log');
}
export async function botMemoryEpisodes(id: string, retention = 'all'): Promise<BotMemoryEpisodesResponse> {
  return request('/api/v1/bots/' + encodeURIComponent(id) + '/memory-episodes?retention=' + encodeURIComponent(retention));
}
export async function botMemoryPolicy(id: string): Promise<BotMemoryPolicy> {
  return request('/api/v1/bots/' + encodeURIComponent(id) + '/memory-policy');
}
export async function patchBotMemoryPolicy(
  id: string,
  patch: {
    quota_items?: number; quota_episodes?: number; quota_nodes?: number; quota_bytes?: number;
    warm_episode_days?: number; cold_episode_days?: number;
  }
): Promise<BotMemoryPolicy> {
  return request('/api/v1/bots/' + encodeURIComponent(id) + '/memory-policy', {
    method: 'PATCH', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(patch)
  });
}

/**
 * The continuity note, the dream schedule and the rolling-summary
 * diagnostics. The Settings memory panel fetches it on open, never on a timer.
 */
export async function botContinuity(id: string): Promise<BotContinuity> {
  return request(`/api/v1/bots/${encodeURIComponent(id)}/continuity`);
}
/**
 * The composed context the next owner turn or wake will use. The
 * optional branch selects the installed summary, exactly as a send would.
 * The wake profile carries the outcomes section and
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
 * The owner's review queue. `expire` runs server-side first, so a
 * proposal whose target vanished arrives as `expired`.
 */
export async function botMemoryProposals(
  id: string,
  status: 'pending' | 'applied' | 'rejected' | 'expired' = 'pending'
): Promise<MemoryProposalListWithExpiry> {
  return request(
    `/api/v1/bots/${encodeURIComponent(id)}/memory-proposals?status=${encodeURIComponent(status)}`
  );
}
/** Atomically apply selected pending proposals. */
export async function bulkApplyMemoryProposals(
  id: string,
  ids: string[],
  confirmProtected = false
): Promise<{ applied: number }> {
  const body: BulkMemoryProposalRequest = { ids, confirm_protected: confirmProtected };
  return request(`/api/v1/bots/${encodeURIComponent(id)}/memory-proposals/bulk-apply`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body)
  });
}
/** Atomically reject selected pending proposals. */
export async function bulkRejectMemoryProposals(id: string, ids: string[]): Promise<{ rejected: number }> {
  return request(`/api/v1/bots/${encodeURIComponent(id)}/memory-proposals/bulk-reject`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ ids })
  });
}
/** Apply one pending proposal. A protected target needs confirmation. */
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
/** Reject one pending proposal. No memory is touched. */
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
 * Enqueue a dream wake now. The server coalesces the request into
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
  let dropped = false;
  const handler = (event: MessageEvent<string>) => {
    try {
      const payload = JSON.parse(event.data ?? '{}') as { scope?: string };
      onChanged(typeof payload.scope === 'string' ? payload.scope : 'notifications');
    } catch {
      onChanged('notifications');
    }
  };
  // The runtime closes a connection at its lifetime ceiling and the stream
  // never replays rows. A changed event sent while the browser was between
  // connections is gone, so the open after a failure refetches through the
  // same workspace-change path; the first open follows the boot load.
  const failed = () => {
    dropped = true;
  };
  const opened = () => {
    if (!dropped) return;
    dropped = false;
    onChanged('tasks');
  };
  source.addEventListener('changed', handler as EventListener);
  source.addEventListener('error', failed);
  source.addEventListener('open', opened);
  return () => {
    source.removeEventListener('changed', handler as EventListener);
    source.removeEventListener('error', failed);
    source.removeEventListener('open', opened);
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
  if (query.cold !== undefined) params.set('cold', query.cold ? 'true' : 'false');
  if (query.limit !== undefined) params.set('limit', String(query.limit));
  if (query.offset !== undefined) params.set('offset', String(query.offset));
  const suffix = params.toString();
  return request(`/api/v1/memories${suffix ? `?${suffix}` : ''}`);
}
export type MemoryStatusTarget =
  | { scope: 'global' }
  | { scope: 'project'; folder_id: string };

export async function memoryStatus(target?: MemoryStatusTarget): Promise<MemoryStatusOverview> {
  if (!target) return request('/api/v1/memories/status');
  const params = new URLSearchParams({ scope: target.scope });
  if (target.scope === 'project') params.set('folder_id', target.folder_id);
  return request(`/api/v1/memories/status?${params.toString()}`);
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
/** One Library asset by id, for the `?asset=` focus link. */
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
/** Per-bot grants and exact-parameter MCP approvals. */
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
/** The per-bot capability policy (allow / ask / block). */
export async function botCapabilityPolicy(id: string): Promise<CapabilityPolicy> {
  return request('/api/v1/bots/' + encodeURIComponent(id) + '/capability-policy');
}
export async function setBotCapabilityPolicy(
  id: string,
  capability: string,
  mode: CapabilityPolicyEntry['mode']
): Promise<CapabilityPolicy> {
  return request('/api/v1/bots/' + encodeURIComponent(id) + '/capability-policy', {
    method: 'PATCH', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ capability, mode })
  });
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
/**
 * Request transient read-aloud audio for the given text. The server sends the
 * text only to the configured provider and returns audio bytes or a typed JSON
 * error carrying a safe message.
 */
export async function synthesizeSpeech(text: string, signal?: AbortSignal): Promise<Blob> {
  const response = await fetch('/api/v1/tts/speech', {
    method: 'POST',
    credentials: 'same-origin',
    headers: { Accept: 'audio/*, application/json', 'Content-Type': 'application/json' },
    body: JSON.stringify({ text }),
    signal
  });
  if (!response.ok) {
    throw await apiErrorFromResponse(response, `Read-aloud could not be prepared (${response.status}).`);
  }
  return response.blob();
}
/** Deletes the dedicated browser profile. Refused while a run holds it. */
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
 * Mint a one-hour preview grant. The returned `url` is relative to
 * the sandbox preview origin advertised by `CodingRuntimeStatus.preview_origin`.
 */
export async function codingArtifactPreview(id: string): Promise<CodingPreviewGrant> {
  return request(`/api/v1/coding/artifacts/${encodeURIComponent(id)}/preview`, { method: 'POST' });
}
/** Soft-delete the artifact row from chat and revoke its previews. */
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

function withApiBase(baseUrl: string, path: string): string {
  const base = baseUrl.replace(/\/+$/, '');
  return base ? base + '/' + path.replace(/^\/+/, '') : path;
}

async function request<T>(url: string, init?: RequestInit, baseUrl = ''): Promise<T> {
  const response = await fetch(withApiBase(baseUrl, url), { ...init, headers: { Accept: 'application/json', ...init?.headers } });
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
  let payload: unknown;
  try {
    payload = await response.json();
    const error = payload as ApiError;
    if (error.code) code = error.code;
    if (error.message) message = error.message;
    if (typeof error.retry_after_ms === 'number'
      && Number.isFinite(error.retry_after_ms)
      && error.retry_after_ms >= 0) {
      retryAfterMs = Math.min(error.retry_after_ms, 60_000);
    }
  } catch { /* Keep the bounded generic status message. */ }
  return new ApiRequestError(response.status, code, message, retryAfterMs, payload);
}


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
