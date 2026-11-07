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
export type Conversation = { id: string; title: string; created_at_ms: number; updated_at_ms: number; selected_branch_id: string; archived: boolean; pinned: boolean; folder_id: string | null; folder_name: string | null; instructions?: string | null; model_web_search?: boolean; generating?: boolean };
export type Message = { id: string; conversation_id: string; branch_id: string; parent_id: string | null; role: string; content_json: string; created_at_ms: number };
export type Branch = { id: string; conversation_id: string; name: string; tip_message_id: string | null; created_at_ms: number };
export type ConversationDetail = { conversation: Conversation; messages: Message[]; branches: Branch[] };
export type SearchResult = { message_id: string; conversation_id: string; conversation_title: string; branch_id: string; branch_name: string; role: string; snippet: string; created_at_ms: number };
export type Folder = { id: string; name: string; created_at_ms: number };
export type Draft = { conversation_id: string; content: string; updated_at_ms: number };
export type Attachment = { id: string; name: string; media_type: string; bytes: number; sha256: string };
export type WebEvidence = { id: string; conversation_id: string; title: string; url: string; snippet: string; trust: string; content_snapshot: string | null; snapshot_sha256: string | null; created_at_ms: number; fetched_at_ms: number | null };
export type EggsearchStatus = { enabled: boolean; configured: boolean; message: string; configuration_error: string | null; endpoint: string | null; server_name: string | null; server_version: string | null; protocol: string | null; tools: string[] };
export type AppSettings = { web_search_enabled: boolean };
export type PortableBundle = { format_version: number; sha256: string; data: Record<string, unknown> };
export type Run = { id: string; conversation_id: string; branch_id: string; parent_message_id: string | null; model_connection_id: string; model_id: string; status: 'queued' | 'streaming' | 'completed' | 'cancelled' | 'failed' | 'interrupted'; last_sequence: number; partial_text: string; partial_reasoning: string; instructions_snapshot?: string | null; created_at_ms: number; updated_at_ms: number };
export type GenerationEvent = { version: number; run_id: string; sequence: number; event: { type: 'text_delta'; text: string } | { type: 'reasoning_delta'; text: string } | { type: 'usage'; input_tokens: number | null; output_tokens: number | null } | { type: 'tool_calls_ready'; calls: { id: string; name: string; arguments: string }[] } | { type: 'tool_activity'; phase: string; label: string; evidence_id?: string | null } | { type: 'completed'; finish_reason: string | null } | { type: 'cancelled' } | { type: 'failed'; code: string; message: string } | { type: 'interrupted' } };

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
export async function selectBranch(conversationId: string, branchId: string): Promise<void> { await request(`/api/v1/conversations/${encodeURIComponent(conversationId)}/branches/${encodeURIComponent(branchId)}/select`, { method: 'POST' }); }
export async function editMessage(conversationId: string, messageId: string, content: string, tool?: 'deepresearch'): Promise<Branch> { return request(`/api/v1/conversations/${encodeURIComponent(conversationId)}/messages/${encodeURIComponent(messageId)}/edit`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ content, tool }) }); }
export async function generateFromMessage(messageId: string, model_connection_id: string, model_id: string): Promise<Run> { return request(`/api/v1/messages/${encodeURIComponent(messageId)}/generate`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ model_connection_id, model_id }) }); }
export async function branchMessage(messageId: string): Promise<Conversation> { return request(`/api/v1/messages/${encodeURIComponent(messageId)}/branch`, { method: 'POST' }); }
export async function regenerateMessage(messageId: string, model_connection_id: string, model_id: string): Promise<Run> { return request(`/api/v1/messages/${encodeURIComponent(messageId)}/regenerate`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ model_connection_id, model_id }) }); }
export type PatchConversation = { title?: string; instructions?: string; model_web_search?: boolean };
export async function patchConversation(id: string, body: PatchConversation): Promise<Conversation | undefined> {
  return request(`/api/v1/conversations/${encodeURIComponent(id)}`, { method: 'PATCH', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
}
export async function renameConversation(id: string, title: string): Promise<void> { await patchConversation(id, { title }); }
export async function deleteConversation(id: string): Promise<void> { return request(`/api/v1/conversations/${encodeURIComponent(id)}`, { method: 'DELETE' }); }
export async function latestRun(id: string): Promise<Run | null> { return request(`/api/v1/conversations/${encodeURIComponent(id)}/latest-run`); }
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

export async function streamRunEvents(id: string, after: number, signal: AbortSignal, onEvent: (event: GenerationEvent) => void): Promise<number> {
  const response = await fetch(`/api/v1/runs/${encodeURIComponent(id)}/events?after=${after}`, { signal, headers: { Accept: 'text/event-stream' } });
  if (!response.ok || !response.body) throw new Error(`Run stream failed (${response.status}).`);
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
  if (!response.ok) {
    let message = `Local server request failed (${response.status}).`;
    try {
      const error = await response.json() as ApiError;
      if (error.message) message = error.message;
    } catch { /* Keep the bounded generic status message. */ }
    throw new Error(message);
  }
  return response.json() as Promise<T>;
}
