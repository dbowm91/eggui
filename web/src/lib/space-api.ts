import { ApiRequestError } from './api';

export type Page = {
  id: string;
  parent_id: string | null;
  title: string;
  body_md: string;
  revision: number;
  created_at_ms: number;
  updated_at_ms: number;
  archived_at_ms: number | null;
  auto_apply: boolean;
  last_refresh_at_ms: number | null;
  /** The newest refresh outcome the server can derive: `pending`, `applied`,
   * `rejected`, `superseded` or `no_change`. Null before the server reports one. */
  last_refresh_outcome?: string | null;
};

/** The list shape the server sends: a summary carries no body. */
export type PageSummary = {
  id: string;
  parent_id: string | null;
  title: string;
  revision: number;
  created_at_ms: number;
  updated_at_ms: number;
  archived_at_ms: number | null;
  auto_apply: boolean;
  last_refresh_at_ms: number | null;
};

export type PageRevision = {
  page_id: string;
  revision: number;
  title: string;
  body_md: string;
  author_kind: 'owner' | 'agent' | 'bot' | 'import';
  author_id: string | null;
  note: string | null;
  source_run_id: string | null;
  created_at_ms: number;
};

export type PageChatSummary = {
  id: string;
  title: string;
  created_at_ms: number;
  updated_at_ms: number;
};

export type CreatePageChatInput = { title?: string };

export type PageAsset = {
  page_id: string;
  attachment_id: string;
  position: number;
  caption: string | null;
  created_at_ms: number;
  /** The display name of the referenced file. Null when it is not a Library file. */
  name?: string | null;
  /** The media type of the referenced file, on the same terms as `name`. */
  media_type?: string | null;
  kind?: string;
};

export type PageDetail = Page & {
  path: PageSummary[];
  assets: PageAsset[];
};

export type PageWatch = {
  page_id: string;
  bot_id: string;
  bot_name: string;
  enabled: boolean;
};

export type PageSourceKind = 'library_asset' | 'mcp_tool' | 'url';

export type PageSource = {
  page_id: string;
  kind: PageSourceKind;
  ref: string;
  label: string | null;
  added_at_ms: number;
};

export type CreatePageSourceInput = {
  kind: PageSourceKind;
  ref: string;
  label?: string;
};

export type PageProposalStatus = 'pending' | 'applied' | 'rejected' | 'superseded';

export type PageProposal = {
  id: string;
  page_id: string;
  base_revision: number;
  title: string;
  body_md: string;
  rationale: string | null;
  status: PageProposalStatus;
  created_by_run_id: string | null;
  created_at_ms: number;
  decided_at_ms: number | null;
};

export type PageRefreshResult = { status: 'enqueued'; run_id: string | null };
export type PageScheduleResult = { task_id: string };

/** The model a refresh run uses. A run and a scheduled task both need one,
 * so the owner names it and the server resolves and validates it. */
export type PageRefreshModel = { connectionId: string; modelId: string };
export type PageProposalApplyResult = { revision: number };

export type PageDiffLine = { kind: 'added' | 'removed'; text: string };
export type PageLineDiff = { lines: PageDiffLine[]; beforeCut: boolean; afterCut: boolean; outputCapped: boolean };

export type PageListQuery = {
  query?: string;
  parent?: string;
  archived?: boolean;
  limit?: number;
  offset?: number;
};

export type CreatePageInput = {
  title: string;
  parent_id?: string | null;
  body_md?: string;
};

export type UpdatePageInput = {
  title?: string;
  body_md?: string;
  parent_id?: string | null;
  auto_apply?: boolean;
  expected_revision: number;
};

export type AttachPageAssetInput = {
  attachment_id: string;
  position?: number;
  caption?: string | null;
};

export class SpaceApiError extends ApiRequestError {
  readonly currentRevision?: number;
  readonly currentBodySha256?: string;
  readonly sourceRunId?: string;

  constructor(status: number, code: string, message: string, currentRevision?: number, currentBodySha256?: string, sourceRunId?: string) {
    super(status, code, message);
    this.name = 'SpaceApiError';
    this.currentRevision = currentRevision;
    this.currentBodySha256 = currentBodySha256;
    this.sourceRunId = sourceRunId;
  }
}

const BODY_LIMIT_BYTES = 128 * 1024;
const MAX_LCS_CELLS = 1_000_000;
const MAX_DIFF_LINES = 2_000;

function boundedBody(body: string): { text: string; cut: boolean } {
  let bytes = 0;
  let end = 0;
  for (const character of body) {
    const codePoint = character.codePointAt(0) ?? 0;
    const size = codePoint <= 0x7f ? 1 : codePoint <= 0x7ff ? 2 : codePoint <= 0xffff ? 3 : 4;
    if (bytes + size > BODY_LIMIT_BYTES) return { text: body.slice(0, end), cut: true };
    bytes += size;
    end += character.length;
  }
  return { text: body, cut: false };
}

/** The bounded line diff shared by revision history and proposal review. */
/** The newest refresh outcome the server can report, in words. The
 * server owns the vocabulary; an unknown value is shown as it arrives. */
export function refreshOutcomeLabel(page: { last_refresh_outcome?: string | null }): string {
  const outcome = page.last_refresh_outcome?.trim();
  if (!outcome) return 'not reported by the page API.';
  return REFRESH_OUTCOME_LABELS[outcome] ?? outcome;
}

const REFRESH_OUTCOME_LABELS: Record<string, string> = {
  pending: 'A refresh is pending.',
  applied: 'A proposal was applied.',
  rejected: 'The last proposal was rejected.',
  superseded: 'The last proposal was superseded.',
  no_change: 'The last refresh found no change.'
};

export function pageLineDiff(beforeBody: string, afterBody: string): PageLineDiff {
  const before = boundedBody(beforeBody);
  const after = boundedBody(afterBody);
  const left = before.text.split('\n');
  const right = after.text.split('\n');
  const lines: PageDiffLine[] = [];
  let outputCapped = false;
  const addLine = (kind: PageDiffLine['kind'], text: string) => {
    if (lines.length < MAX_DIFF_LINES) lines.push({ kind, text });
    else outputCapped = true;
  };
  const cells = (left.length + 1) * (right.length + 1);

  if (cells > MAX_LCS_CELLS) {
    let prefix = 0;
    while (prefix < left.length && prefix < right.length && left[prefix] === right[prefix]) prefix += 1;
    let leftEnd = left.length;
    let rightEnd = right.length;
    while (leftEnd > prefix && rightEnd > prefix && left[leftEnd - 1] === right[rightEnd - 1]) {
      leftEnd -= 1;
      rightEnd -= 1;
    }
    for (let index = prefix; index < leftEnd; index += 1) addLine('removed', left[index]);
    for (let index = prefix; index < rightEnd; index += 1) addLine('added', right[index]);
    return { lines, beforeCut: before.cut, afterCut: after.cut, outputCapped };
  }

  const width = right.length + 1;
  const lcs = new Uint32Array(cells);
  for (let i = left.length - 1; i >= 0; i -= 1) {
    for (let j = right.length - 1; j >= 0; j -= 1) {
      const here = i * width + j;
      lcs[here] = left[i] === right[j]
        ? 1 + lcs[(i + 1) * width + j + 1]
        : Math.max(lcs[(i + 1) * width + j], lcs[i * width + j + 1]);
    }
  }

  let i = 0;
  let j = 0;
  while (i < left.length || j < right.length) {
    if (i < left.length && j < right.length && left[i] === right[j]) {
      i += 1;
      j += 1;
    } else if (i < left.length && (j === right.length || lcs[(i + 1) * width + j] >= lcs[i * width + j + 1])) {
      addLine('removed', left[i]);
      i += 1;
    } else if (j < right.length) {
      addLine('added', right[j]);
      j += 1;
    }
  }
  return { lines, beforeCut: before.cut, afterCut: after.cut, outputCapped };
}

export type PageSourceValidationContext = {
  libraryAttachmentIds: string[];
  approvedMcpRefs: string[];
};

/** Returns a user-facing validation message, or null when a source is selectable. */
export function pageSourceValidationError(
  input: CreatePageSourceInput,
  context: PageSourceValidationContext
): string | null {
  const ref = input.ref.trim();
  if (!ref) return 'Enter a source reference.';
  if (input.kind === 'library_asset') {
    if (!/^[0-9a-f]{8}-[0-9a-f]{4}-[1-8][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i.test(ref)
      || !context.libraryAttachmentIds.includes(ref)) {
      return 'Choose an existing Library attachment.';
    }
  } else if (input.kind === 'url') {
    try {
      const url = new URL(ref);
      if (url.protocol !== 'http:' && url.protocol !== 'https:') return 'Enter an http(s) URL.';
    } catch {
      return 'Enter a valid http(s) URL.';
    }
  } else if (input.kind === 'mcp_tool') {
    if (!/^[A-Za-z0-9][A-Za-z0-9._-]*\/[A-Za-z0-9][A-Za-z0-9._-]*$/.test(ref)) {
      return 'Use a server-qualified MCP tool name (server/tool).';
    }
    if (!context.approvedMcpRefs.includes(ref)) return 'Choose an approved MCP tool.';
  }
  return null;
}

function validateInteger(label: string, value: number, minimum: number, maximum: number): void {
  if (!Number.isSafeInteger(value) || value < minimum || value > maximum) {
    throw new RangeError(label + ' must be an integer between ' + minimum + ' and ' + maximum + '.');
  }
}

export function pageListUrl(query: PageListQuery = {}): string {
  const params = new URLSearchParams();
  // The page search is a literal substring match, so % and _ are ordinary characters here.
  if (query.query?.trim()) params.set('query', query.query.trim());
  if (query.parent !== undefined) params.set('parent', query.parent);
  if (query.archived !== undefined) params.set('archived', String(query.archived));
  if (query.limit !== undefined) {
    validateInteger('limit', query.limit, 1, 100);
    params.set('limit', String(query.limit));
  }
  if (query.offset !== undefined) {
    validateInteger('offset', query.offset, 0, Number.MAX_SAFE_INTEGER);
    params.set('offset', String(query.offset));
  }
  const suffix = params.toString();
  return '/api/v1/pages' + (suffix ? '?' + suffix : '');
}

function pagePath(id: string): string {
  return '/api/v1/pages/' + encodeURIComponent(id);
}

async function request<T>(url: string, init?: RequestInit): Promise<T> {
  const response = await fetch(url, {
    ...init,
    headers: { Accept: 'application/json', ...init?.headers }
  });
  if (response.status === 204) return undefined as T;
  if (!response.ok) {
    let payload: { code?: string; message?: string; current_revision?: number; current_body_sha256?: string; source_run_id?: string } = {};
    try { payload = await response.json() as typeof payload; } catch { /* Keep the bounded fallback below. */ }
    throw new SpaceApiError(
      response.status,
      payload.code ?? 'request_failed',
      payload.message ?? 'Space request failed (' + response.status + ').',
      payload.current_revision,
      payload.current_body_sha256,
      payload.source_run_id
    );
  }
  return response.json() as Promise<T>;
}

function pageRows(value: PageSummary[] | { pages?: PageSummary[]; items?: PageSummary[] }): PageSummary[] {
  const rows = Array.isArray(value) ? value : value.pages ?? value.items ?? [];
  return rows.map(page => ({ ...page, auto_apply: page.auto_apply ?? false, last_refresh_at_ms: page.last_refresh_at_ms ?? null }));
}

function pageValue(value: Page | { page: Page }): Page {
  const page = 'page' in value ? value.page : value;
  return { ...page, auto_apply: page.auto_apply ?? false, last_refresh_at_ms: page.last_refresh_at_ms ?? null };
}

export async function listPages(query: PageListQuery = {}): Promise<PageSummary[]> {
  return pageRows(await request<PageSummary[] | { pages?: PageSummary[]; items?: PageSummary[] }>(pageListUrl(query)));
}

export async function createPage(input: CreatePageInput): Promise<Page> {
  return pageValue(await request<Page | { page: Page }>('/api/v1/pages', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(input)
  }));
}

export async function getPage(id: string): Promise<PageDetail> {
  const result = await request<PageDetail | { page: Page; path?: PageSummary[]; ancestors?: PageSummary[]; assets?: PageAsset[] }>(pagePath(id));
  if ('page' in result) {
    return {
      ...pageValue(result.page),
      path: result.path ?? result.ancestors ?? [],
      assets: result.assets ?? []
    };
  }
  return { ...pageValue(result), path: result.path ?? [], assets: result.assets ?? [] };
}

export async function updatePage(id: string, input: UpdatePageInput): Promise<Page> {
  return pageValue(await request<Page | { page: Page }>(pagePath(id), {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(input)
  }));
}

export type PageChecklistToggleInput = {
  expected_revision: number;
  line: number;
  checked: boolean;
  expect_text: string;
};

/**
 * Space M008: check or uncheck one checklist item.
 *
 * The write is line addressed and revision checked: a stale revision throws
 * the 409 conflict shape and a moved line throws 400 checklist_line_moved.
 */
export async function togglePageChecklist(id: string, input: PageChecklistToggleInput): Promise<Page> {
  return pageValue(await request<Page | { page: Page }>(pagePath(id) + '/checklist', {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(input)
  }));
}

/**
 * Space M010: move a page one slot up or down among its siblings.
 *
 * The server swaps the positions in one transaction and returns the new
 * sibling order, so the client never has to recompute it.
 */
export async function reorderPage(id: string, direction: 'up' | 'down'): Promise<PageSummary[]> {
  const result = await request<PageSummary[] | { pages?: PageSummary[]; items?: PageSummary[] }>(
    pagePath(id) + '/order',
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ direction })
    }
  );
  return pageRows(result);
}

export async function archivePage(id: string): Promise<void> {
  await request(pagePath(id) + '/archive', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{}' });
}

export async function restorePage(id: string): Promise<void> {
  await request(pagePath(id) + '/restore', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{}' });
}

export async function listPageRevisions(id: string, limit = 50): Promise<PageRevision[]> {
  validateInteger('limit', limit, 1, 50);
  const result = await request<PageRevision[] | { revisions?: PageRevision[]; items?: PageRevision[] }>(
    pagePath(id) + '/revisions?limit=' + limit
  );
  const rows = Array.isArray(result) ? result : result.revisions ?? result.items ?? [];
  return rows.map(revision => ({ ...revision, source_run_id: revision.source_run_id ?? null }));
}

function pageChatRows(value: PageChatSummary[] | { chats?: PageChatSummary[]; items?: PageChatSummary[] }): PageChatSummary[] {
  if (Array.isArray(value)) return value;
  return value.chats ?? value.items ?? [];
}

function pageChatValue(value: PageChatSummary | { chat?: PageChatSummary; conversation?: PageChatSummary }): PageChatSummary {
  if ('chat' in value && value.chat) return value.chat;
  if ('conversation' in value && value.conversation) return value.conversation;
  return value as PageChatSummary;
}

export async function listPageChats(pageId: string): Promise<PageChatSummary[]> {
  const result = await request<PageChatSummary[] | { chats?: PageChatSummary[]; items?: PageChatSummary[] }>(
    pagePath(pageId) + '/chats'
  );
  return pageChatRows(result);
}

export async function createPageChat(pageId: string, input?: CreatePageChatInput): Promise<PageChatSummary> {
  const result = await request<PageChatSummary | { chat?: PageChatSummary; conversation?: PageChatSummary }>(
    pagePath(pageId) + '/chats',
    { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(input ?? {}) }
  );
  return pageChatValue(result);
}

export async function restorePageRevision(id: string, revision: number, expectedRevision: number): Promise<Page> {
  validateInteger('revision', revision, 1, Number.MAX_SAFE_INTEGER);
  validateInteger('expected_revision', expectedRevision, 1, Number.MAX_SAFE_INTEGER);
  return pageValue(await request<Page | { page: Page }>(
    pagePath(id) + '/revisions/' + revision + '/restore',
    { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ expected_revision: expectedRevision }) }
  ));
}

export async function attachPageAsset(id: string, input: AttachPageAssetInput): Promise<PageAsset> {
  return request<PageAsset>(pagePath(id) + '/assets', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(input)
  });
}

export async function detachPageAsset(id: string, attachmentId: string): Promise<void> {
  await request(pagePath(id) + '/assets/' + encodeURIComponent(attachmentId), { method: 'DELETE' });
}



function pageSourceRows(value: PageSource[] | { sources?: PageSource[]; items?: PageSource[] }): PageSource[] {
  return Array.isArray(value) ? value : value.sources ?? value.items ?? [];
}

function pageProposalRows(value: PageProposal[] | { proposals?: PageProposal[]; items?: PageProposal[] }): PageProposal[] {
  return Array.isArray(value) ? value : value.proposals ?? value.items ?? [];
}

/** List the bots and enabled state watching this page. */
export async function listPageWatches(id: string): Promise<PageWatch[]> {
  return request<PageWatch[]>(pagePath(id) + '/watches');
}

/** Set whether a bot watches this page. */
export async function setPageWatch(id: string, botId: string, enabled: boolean): Promise<void> {
  await request<void>(pagePath(id) + '/watches/' + encodeURIComponent(botId), {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ enabled })
  });
}

export async function listPageSources(pageId: string): Promise<PageSource[]> {
  const result = await request<PageSource[] | { sources?: PageSource[]; items?: PageSource[] }>(pagePath(pageId) + '/sources');
  return pageSourceRows(result);
}

export async function addPageSource(pageId: string, input: CreatePageSourceInput): Promise<PageSource> {
  return request<PageSource>(pagePath(pageId) + '/sources', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(input)
  });
}

export async function removePageSource(pageId: string, kind: PageSourceKind, ref: string): Promise<void> {
  await request(pagePath(pageId) + '/sources/' + encodeURIComponent(kind) + '/' + encodeURIComponent(ref), { method: 'DELETE' });
}

export async function listPageProposals(pageId: string, status?: PageProposalStatus): Promise<PageProposal[]> {
  const query = status ? '?status=' + encodeURIComponent(status) : '';
  const result = await request<PageProposal[] | { proposals?: PageProposal[]; items?: PageProposal[] }>(pagePath(pageId) + '/proposals' + query);
  return pageProposalRows(result);
}

export async function applyPageProposal(pageId: string, proposalId: string, expectedRevision: number): Promise<PageProposalApplyResult> {
  validateInteger('expected_revision', expectedRevision, 1, Number.MAX_SAFE_INTEGER);
  return request<PageProposalApplyResult>(pagePath(pageId) + '/proposals/' + encodeURIComponent(proposalId) + '/apply', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ expected_revision: expectedRevision })
  });
}

export async function rejectPageProposal(pageId: string, proposalId: string): Promise<{ status: 'rejected' }> {
  return request<{ status: 'rejected' }>(pagePath(pageId) + '/proposals/' + encodeURIComponent(proposalId) + '/reject', {
    method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{}'
  });
}

function refreshModelBody(model: PageRefreshModel): { model_connection_id: string; model_id: string } {
  return { model_connection_id: model.connectionId, model_id: model.modelId };
}

const pageRefreshModelKey = (pageId: string) => 'eggui.pageRefreshModel.' + pageId;

/** Remember the model a page's refresh uses, so a reload does not silently
 * drop it. The memory is browser-local; the scheduled task keeps its own
 * server-side copy. */
export function rememberPageRefreshModel(pageId: string, model: PageRefreshModel): void {
  try { localStorage.setItem(pageRefreshModelKey(pageId), JSON.stringify(model)); } catch { /* The current selection still works. */ }
}

/** The model last used to refresh this page, or null when there is none. */
export function pageRefreshModelFor(pageId: string): PageRefreshModel | null {
  try {
    const raw = localStorage.getItem(pageRefreshModelKey(pageId));
    if (!raw) return null;
    const parsed = JSON.parse(raw) as Partial<PageRefreshModel> | null;
    const connectionId = typeof parsed?.connectionId === 'string' ? parsed.connectionId.trim() : '';
    const modelId = typeof parsed?.modelId === 'string' ? parsed.modelId.trim() : '';
    if (!connectionId || !modelId) return null;
    return { connectionId, modelId };
  } catch {
    return null;
  }
}

export async function refreshPage(pageId: string, model: PageRefreshModel): Promise<PageRefreshResult> {
  return request<PageRefreshResult>(pagePath(pageId) + '/refresh', {
    method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(refreshModelBody(model))
  });
}

export async function schedulePageRefresh(pageId: string, model: PageRefreshModel): Promise<PageScheduleResult> {
  return request<PageScheduleResult>(pagePath(pageId) + '/schedule', {
    method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(refreshModelBody(model))
  });
}

export async function removePageRefreshSchedule(pageId: string): Promise<void> {
  await request(pagePath(pageId) + '/schedule', { method: 'DELETE' });
}

export async function exportPageMarkdown(id: string, includeSubpages = true): Promise<string> {
  const url = pagePath(id) + '/export?format=md&include_subpages=' + String(includeSubpages);
  const response = await fetch(url, { headers: { Accept: 'text/markdown' } });
  if (!response.ok) {
    let payload: { code?: string; message?: string } = {};
    try { payload = await response.json() as typeof payload; } catch { /* Keep the fallback. */ }
    throw new SpaceApiError(response.status, payload.code ?? 'request_failed', payload.message ?? 'Space export failed (' + response.status + ').');
  }
  return response.text();
}
