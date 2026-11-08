export type ApiError = { version: number; code: string; message: string };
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
export type Model = { id: string; owned_by: string | null };
export type Conversation = { id: string; title: string; created_at_ms: number; updated_at_ms: number; selected_branch_id: string; archived: boolean; pinned: boolean; folder_id: string | null; folder_name: string | null; instructions?: string | null; model_web_search?: boolean; model_ui?: boolean; model_plugins?: boolean; memory_enabled?: boolean; generating?: boolean };
export type Message = { id: string; conversation_id: string; branch_id: string; parent_id: string | null; role: string; content_json: string; created_at_ms: number };
export type Branch = { id: string; conversation_id: string; name: string; tip_message_id: string | null; created_at_ms: number };
export type ConversationDetail = { conversation: Conversation; messages: Message[]; branches: Branch[] };
export type SearchResult = { message_id: string; conversation_id: string; conversation_title: string; branch_id: string; branch_name: string; role: string; snippet: string; created_at_ms: number };
export type MemoryMode = 'project_only' | 'inherit_global' | 'off';
export type Folder = { id: string; name: string; created_at_ms: number; memory_mode: MemoryMode };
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
export type Attachment = { id: string; name: string; media_type: string; bytes: number; sha256: string };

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
export type PluginTool = {
  name: string;
  namespaced_name: string;
  description: string;
  input_schema: unknown;
  visibility: string[];
  ui?: PluginToolUi;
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
export type EggsearchStatus = { enabled: boolean; configured: boolean; message: string; configuration_error: string | null; endpoint: string | null; server_name: string | null; server_version: string | null; protocol: string | null; tools: string[] };
export type WebSearchTier = 'standard' | 'thorough';
export type AppSettings = {
  web_search_enabled: boolean;
  memory_enabled: boolean;
  memory_auto_capture: boolean;
  memory_sensitive_auto_capture: boolean;
  web_search_max_tier: WebSearchTier;
  web_search_standard_deadline_seconds: number;
  web_search_thorough_deadline_seconds: number;
  web_search_resolver_domains?: string;
  web_search_subagent_enabled: boolean;
  web_search_subagent_model: string;
  web_search_subagent_max_global: number;
  web_search_subagent_max_per_run: number;
};
export type ResearchPaper = { attachment_id: string; name: string; media_type?: string; bytes: number; title: string; cited_sources: number; source_count: number; verification?: 'verified' | 'draft' };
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
export type MemoryJobState = 'queued' | 'running' | 'failed' | 'done' | 'cancelled';
export type MemoryJobCounts = Partial<Record<MemoryJobState, number>>;
export type MemoryStatusOverview = {
  memory_enabled: boolean;
  auto_capture: boolean;
  sensitive_auto_capture: boolean;
  global_items: number;
  project_items: number;
  jobs: MemoryJobCounts;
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
  entities: string[];
  created_at_ms: number;
  updated_at_ms: number;
  last_used_at_ms: number | null;
  use_count: number;
  user_edited: boolean;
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
export type Run = { id: string; conversation_id: string; branch_id: string; parent_message_id: string | null; model_connection_id: string; model_id: string; status: 'queued' | 'streaming' | 'completed' | 'cancelled' | 'failed' | 'interrupted'; last_sequence: number; partial_text: string; partial_reasoning: string; instructions_snapshot?: string | null; created_at_ms: number; updated_at_ms: number };
export type GenerationEvent = { version: number; run_id: string; sequence: number; event: { type: 'text_delta'; text: string } | { type: 'reasoning_delta'; text: string } | { type: 'usage'; input_tokens: number | null; output_tokens: number | null } | { type: 'tool_calls_ready'; calls: { id: string; name: string; arguments: string }[] } | { type: 'tool_activity'; phase: string; label: string; evidence_id?: string | null; aspect_id?: string | null } | { type: 'widget_ready'; widget_id: string; plugin_id: string; resource_uri: string; tool_call_id: string; tool_name: string; input: Record<string, unknown>; content_text: string; structured_content: unknown; meta: Record<string, unknown>; ui_meta: { prefers_border?: boolean; domain?: string; csp?: unknown } } | { type: 'completed'; finish_reason: string | null; final_text?: string; research_paper?: ResearchPaper; gaps?: string[] } | { type: 'cancelled' } | { type: 'failed'; code: string; message: string } | { type: 'interrupted' } };
export type IncognitoLimits = {
  max_sessions: number;
  max_input_bytes: number;
  max_output_bytes: number;
  idle_ttl_ms: number;
  absolute_ttl_ms: number;
};
export type IncognitoSession = { session_id: string; expires_at_ms: number; limits: IncognitoLimits };
export type IncognitoRunStart = { run_id: string; sequence: number };

export class ApiRequestError extends Error {
  readonly status: number;
  readonly code: string;

  constructor(status: number, code: string, message: string) {
    super(message);
    this.name = 'ApiRequestError';
    this.status = status;
    this.code = code;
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

export async function conversations(includeArchived = false): Promise<Conversation[]> { return request(`/api/v1/conversations?include_archived=${includeArchived}`); }
export async function searchMessages(q: string, offset = 0, includeArchived = false): Promise<SearchResult[]> { return request(`/api/v1/search?q=${encodeURIComponent(q)}&limit=20&offset=${offset}&include_archived=${includeArchived}`); }
export async function rebuildSearchIndex(): Promise<void> { await request('/api/v1/search/rebuild', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{}' }); }
export async function folders(): Promise<Folder[]> { return request('/api/v1/folders'); }
export async function createFolder(name: string): Promise<Folder> { return request('/api/v1/folders', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ name }) }); }
export async function updateFolder(id: string, input: { memory_mode: MemoryMode }): Promise<Folder> {
  return request(`/api/v1/folders/${encodeURIComponent(id)}`, { method: 'PATCH', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(input) });
}
export async function updateOrganization(id: string, body: { pinned?: boolean; archived?: boolean }): Promise<void> { await request(`/api/v1/conversations/${encodeURIComponent(id)}/organization`, { method: 'PUT', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) }); }
export async function assignFolder(id: string, folder_id: string): Promise<void> { await request(`/api/v1/conversations/${encodeURIComponent(id)}/folder`, { method: 'PUT', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ folder_id }) }); }
export async function unfileConversation(id: string): Promise<void> { await request(`/api/v1/conversations/${encodeURIComponent(id)}/folder`, { method: 'DELETE' }); }
export async function getDraft(id: string): Promise<Draft | null> { return request(`/api/v1/conversations/${encodeURIComponent(id)}/draft`); }
export async function saveDraft(id: string, content: string): Promise<void> { await request(`/api/v1/conversations/${encodeURIComponent(id)}/draft`, { method: 'PUT', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ content }) }); }
export async function clearDraft(id: string): Promise<void> { await request(`/api/v1/conversations/${encodeURIComponent(id)}/draft`, { method: 'DELETE' }); }
export async function exportBundle(): Promise<PortableBundle> { return request('/api/v1/export'); }
export async function importBundle(bundle: PortableBundle, mode: 'merge' | 'replace', dry_run: boolean): Promise<{ preview: { conversations: number; branches: number; messages: number; runs: number; existing_id_conflicts: number }; imported: boolean }> {
  return request('/api/v1/import', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ bundle, mode, dry_run }) });
}
export async function createConversation(): Promise<Conversation> {
  return request('/api/v1/conversations', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{}' });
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
export async function generateFromMessage(messageId: string, model_connection_id: string, model_id: string): Promise<Run> { return request(`/api/v1/messages/${encodeURIComponent(messageId)}/generate`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ model_connection_id, model_id }) }); }
export async function branchMessage(messageId: string): Promise<Conversation> { return request(`/api/v1/messages/${encodeURIComponent(messageId)}/branch`, { method: 'POST' }); }
export async function regenerateMessage(messageId: string, model_connection_id: string, model_id: string): Promise<Run> { return request(`/api/v1/messages/${encodeURIComponent(messageId)}/regenerate`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ model_connection_id, model_id }) }); }
export type PatchConversation = { title?: string; instructions?: string; model_web_search?: boolean; model_ui?: boolean; model_plugins?: boolean; memory_enabled?: boolean };
export async function patchConversation(id: string, body: PatchConversation): Promise<Conversation | undefined> {
  return request(`/api/v1/conversations/${encodeURIComponent(id)}`, { method: 'PATCH', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
}
export async function renameConversation(id: string, title: string): Promise<void> { await patchConversation(id, { title }); }
export async function deleteConversation(id: string, deleteDerivedMemories = false): Promise<void> {
  const query = `?delete_derived_memories=${deleteDerivedMemories ? 'true' : 'false'}`;
  return request(`/api/v1/conversations/${encodeURIComponent(id)}${query}`, { method: 'DELETE' });
}
export async function latestRun(id: string): Promise<Run | null> { return request(`/api/v1/conversations/${encodeURIComponent(id)}/latest-run`); }
export async function memories(query: MemoryListQuery = {}): Promise<MemoryItem[]> {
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
export async function uploadAttachment(file: File, onProgress?: (percent: number) => void): Promise<Attachment> {
  return new Promise((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    xhr.open('POST', '/api/v1/attachments');
    xhr.setRequestHeader('Content-Type', file.type || 'application/octet-stream');
    xhr.setRequestHeader('X-Eggui-Filename', file.name);
    xhr.upload.onprogress = event => { if (event.lengthComputable) onProgress?.(Math.round((event.loaded / event.total) * 100)); };
    xhr.onerror = () => reject(new Error('Upload could not reach the local server.'));
    xhr.onload = () => {
      if (xhr.status < 200 || xhr.status >= 300) { try { const error = JSON.parse(xhr.responseText) as { message?: string }; reject(new Error(error.message ?? `Upload failed (${xhr.status}).`)); } catch { reject(new Error(`Upload failed (${xhr.status}).`)); } return; }
      resolve(JSON.parse(xhr.responseText) as Attachment);
    };
    xhr.send(file);
  });
}
export async function deleteAttachment(id: string): Promise<void> { await request(`/api/v1/attachments/${encodeURIComponent(id)}`, { method: 'DELETE' }); }
export async function eggsearchStatus(): Promise<EggsearchStatus> { return request('/api/v1/integrations/eggsearch'); }
export async function appSettings(): Promise<AppSettings> { return request('/api/v1/settings'); }
export async function updateAppSettings(input: Partial<AppSettings>): Promise<AppSettings> { return request('/api/v1/settings', { method: 'PATCH', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(input) }); }
export async function searchWeb(id: string, query: string): Promise<{ results: WebEvidence[]; warnings: string[] }> { return request(`/api/v1/conversations/${encodeURIComponent(id)}/web-search`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ query, max_results: 5 }) }); }
export async function conversationEvidence(id: string): Promise<WebEvidence[]> { return request(`/api/v1/conversations/${encodeURIComponent(id)}/evidence`); }
export async function fetchEvidence(id: string, evidenceId: string): Promise<WebEvidence> { return request(`/api/v1/conversations/${encodeURIComponent(id)}/evidence/${encodeURIComponent(evidenceId)}/fetch`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{}' }); }
export async function startRun(id: string, body: { user_content: string; tool?: 'deepresearch'; attachment_ids?: string[]; evidence_ids?: string[]; model_connection_id: string; model_id: string }): Promise<Run> {
  return request(`/api/v1/conversations/${encodeURIComponent(id)}/runs`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
}
export async function cancelRun(id: string): Promise<Run> {
  return request(`/api/v1/runs/${encodeURIComponent(id)}/cancel`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{}' });
}
export async function retryRun(id: string): Promise<Run> {
  return request(`/api/v1/runs/${encodeURIComponent(id)}/retry`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{}' });
}

export async function createIncognitoSession(): Promise<IncognitoSession> {
  return request('/api/v1/incognito/sessions', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{}' });
}
export async function startIncognitoRun(sessionId: string, body: { prompt: string; model_connection_id: string; model_id: string }): Promise<IncognitoRunStart> {
  return request(`/api/v1/incognito/sessions/${encodeURIComponent(sessionId)}/runs`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body)
  });
}
export async function cancelIncognitoRun(sessionId: string): Promise<{ cancelled: boolean }> {
  return request(`/api/v1/incognito/sessions/${encodeURIComponent(sessionId)}/cancel`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: '{}'
  });
}
export async function deleteIncognitoSession(sessionId: string, keepalive = false): Promise<void> {
  await request(`/api/v1/incognito/sessions/${encodeURIComponent(sessionId)}`, { method: 'DELETE', keepalive });
}

export async function streamRunEvents(id: string, after: number, signal: AbortSignal, onEvent: (event: GenerationEvent) => void): Promise<number> {
  return streamGenerationEvents(`/api/v1/runs/${encodeURIComponent(id)}/events?after=${after}`, signal, onEvent, 'Run');
}

export async function streamIncognitoEvents(sessionId: string, after: number, signal: AbortSignal, onEvent: (event: GenerationEvent) => void): Promise<number> {
  return streamGenerationEvents(
    `/api/v1/incognito/sessions/${encodeURIComponent(sessionId)}/events?after=${after}`,
    signal,
    onEvent,
    'Incognito'
  );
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

async function apiErrorFromResponse(response: Response, fallback: string): Promise<ApiRequestError> {
  let code = 'request_failed';
  let message = fallback;
  try {
    const error = await response.json() as ApiError;
    if (error.code) code = error.code;
    if (error.message) message = error.message;
  } catch { /* Keep the bounded generic status message. */ }
  return new ApiRequestError(response.status, code, message);
}
