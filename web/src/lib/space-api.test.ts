import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  addPageSource, applyPageProposal, createPageChat, listPageChats, listPageProposals, listPageRevisions,
  listPageSources, pageRefreshModelFor, pageSourceValidationError, refreshPage, rejectPageProposal,
  rememberPageRefreshModel, refreshOutcomeLabel, removePageRefreshSchedule, removePageSource, schedulePageRefresh, SpaceApiError,
  updatePage, type PageChatSummary
} from './space-api';

afterEach(() => vi.unstubAllGlobals());

const chat: PageChatSummary = { id: 'chat-1', title: 'Page chat', created_at_ms: 1, updated_at_ms: 2 };
function response(body: unknown, status = 200) {
  return { ok: status >= 200 && status < 300, status, json: vi.fn().mockResolvedValue(body) };
}

describe('refresh outcome copy', () => {
  it('reports missing outcomes without referring to internal APIs', () => {
    expect(refreshOutcomeLabel({})).toBe('No refresh outcome recorded.');
  });
});

describe('page chat API', () => {
  it.each([
    ['bare array', [chat]],
    ['chats envelope', { chats: [chat] }],
    ['items envelope', { items: [chat] }]
  ])('accepts the %s list response', async (_label, body) => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(response(body)));
    await expect(listPageChats('page-1')).resolves.toEqual([chat]);
  });

  it.each([
    ['bare object', chat],
    ['chat envelope', { chat }],
    ['conversation envelope', { conversation: chat }]
  ])('accepts the %s creation response', async (_label, body) => {
    const fetchMock = vi.fn().mockResolvedValue(response(body));
    vi.stubGlobal('fetch', fetchMock);
    await expect(createPageChat('page-1')).resolves.toEqual(chat);
    expect(fetchMock).toHaveBeenCalledWith('/api/v1/pages/page-1/chats', expect.objectContaining({ method: 'POST' }));
  });

  it('surfaces a missing page as a readable SpaceApiError', async () => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(response({ code: 'page_not_found', message: 'Page does not exist.' }, 404)));
    await expect(listPageChats('missing')).rejects.toMatchObject({
      status: 404, code: 'page_not_found', message: 'Page does not exist.'
    });
  });

  it('treats a missing source run id in a revision as null', async () => {
    const { source_run_id: _source, ...legacyRevision } = {
      page_id: 'page-1', revision: 1, title: 'First', body_md: '', author_kind: 'owner' as const,
      author_id: null, note: null, source_run_id: null, created_at_ms: 1
    };
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(response([legacyRevision])));
    await expect(listPageRevisions('page-1')).resolves.toEqual([{ ...legacyRevision, source_run_id: null }]);
  });
});

describe('living page API', () => {
  const source = { page_id: 'page-1', kind: 'url' as const, ref: 'https://example.test', label: 'Example', added_at_ms: 1 };
  const proposal = {
    id: 'proposal-1', page_id: 'page-1', base_revision: 3, title: 'Candidate', body_md: 'New body',
    rationale: 'Updated the source facts.', status: 'pending' as const, created_by_run_id: 'run-1',
    created_at_ms: 2, decided_at_ms: null
  };

  it.each([
    ['bare array', [source]],
    ['sources envelope', { sources: [source] }],
    ['items envelope', { items: [source] }]
  ])('accepts the %s source list response', async (_label, body) => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(response(body)));
    await expect(listPageSources('page-1')).resolves.toEqual([source]);
  });

  it('adds a source with the exact request body', async () => {
    const fetchMock = vi.fn().mockResolvedValue(response(source));
    vi.stubGlobal('fetch', fetchMock);
    await expect(addPageSource('page-1', { kind: 'url', ref: source.ref, label: source.label })).resolves.toEqual(source);
    expect(fetchMock).toHaveBeenCalledWith('/api/v1/pages/page-1/sources', expect.objectContaining({
      method: 'POST', body: JSON.stringify({ kind: 'url', ref: source.ref, label: source.label })
    }));
  });

  it('URL-encodes the ref segment when removing a source', async () => {
    const fetchMock = vi.fn().mockResolvedValue(response(undefined, 204));
    vi.stubGlobal('fetch', fetchMock);
    await removePageSource('page-1', 'mcp_tool', 'notes/read file');
    expect(fetchMock).toHaveBeenCalledWith('/api/v1/pages/page-1/sources/mcp_tool/notes%2Fread%20file', expect.objectContaining({ method: 'DELETE' }));
  });

  it('validates all three source kinds before making a request', () => {
    const context = { libraryAttachmentIds: ['123e4567-e89b-42d3-a456-426614174000'], approvedMcpRefs: ['notes/read_file'] };
    expect(pageSourceValidationError({ kind: 'url', ref: 'ftp://example.test' }, context)).toContain('http(s)');
    expect(pageSourceValidationError({ kind: 'url', ref: 'https://example.test/path' }, context)).toBeNull();
    expect(pageSourceValidationError({ kind: 'library_asset', ref: '123e4567-e89b-42d3-a456-426614174001' }, context)).toContain('existing Library');
    expect(pageSourceValidationError({ kind: 'library_asset', ref: '123e4567-e89b-42d3-a456-426614174000' }, context)).toBeNull();
    expect(pageSourceValidationError({ kind: 'mcp_tool', ref: 'read_file' }, context)).toContain('server-qualified');
    expect(pageSourceValidationError({ kind: 'mcp_tool', ref: 'notes/remove' }, context)).toContain('approved MCP');
    expect(pageSourceValidationError({ kind: 'mcp_tool', ref: 'notes/read_file' }, context)).toBeNull();
  });

  it.each([
    ['bare array', [proposal]],
    ['proposals envelope', { proposals: [proposal] }],
    ['items envelope', { items: [proposal] }]
  ])('accepts the %s proposal list response', async (_label, body) => {
    const fetchMock = vi.fn().mockResolvedValue(response(body));
    vi.stubGlobal('fetch', fetchMock);
    await expect(listPageProposals('page-1', 'pending')).resolves.toEqual([proposal]);
    expect(fetchMock).toHaveBeenCalledWith('/api/v1/pages/page-1/proposals?status=pending', expect.anything());
  });

  it('applies with expected_revision and encodes the proposal id', async () => {
    const fetchMock = vi.fn().mockResolvedValue(response({ revision: 4 }));
    vi.stubGlobal('fetch', fetchMock);
    await expect(applyPageProposal('page-1', 'proposal/1', 3)).resolves.toEqual({ revision: 4 });
    expect(fetchMock).toHaveBeenCalledWith('/api/v1/pages/page-1/proposals/proposal%2F1/apply', expect.objectContaining({
      method: 'POST', body: JSON.stringify({ expected_revision: 3 })
    }));
  });

  it('preserves the stale proposal code and message', async () => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(response({ code: 'page_proposal_stale', message: 'Proposal base revision is stale.' }, 409)));
    await expect(applyPageProposal('page-1', 'proposal-1', 3)).rejects.toMatchObject({
      status: 409, code: 'page_proposal_stale', message: 'Proposal base revision is stale.'
    });
  });

  it('rejects a proposal using the reject route', async () => {
    const fetchMock = vi.fn().mockResolvedValue(response({ status: 'rejected' }));
    vi.stubGlobal('fetch', fetchMock);
    await expect(rejectPageProposal('page-1', 'proposal-1')).resolves.toEqual({ status: 'rejected' });
    expect(fetchMock).toHaveBeenCalledWith('/api/v1/pages/page-1/proposals/proposal-1/reject', expect.objectContaining({ method: 'POST', body: '{}' }));
  });

  it('uses refresh and schedule routes and deletes a schedule', async () => {
    const fetchMock = vi.fn()
      .mockResolvedValueOnce(response({ status: 'enqueued', run_id: 'run-1' }))
      .mockResolvedValueOnce(response({ task_id: 'task-1' }))
      .mockResolvedValueOnce(response(undefined, 204));
    vi.stubGlobal('fetch', fetchMock);
    const model = { connectionId: 'c-1', modelId: 'm-1' };
    await expect(refreshPage('page-1', model)).resolves.toEqual({ status: 'enqueued', run_id: 'run-1' });
    await expect(schedulePageRefresh('page-1', model)).resolves.toEqual({ task_id: 'task-1' });
    await expect(removePageRefreshSchedule('page-1')).resolves.toBeUndefined();
    expect(fetchMock.mock.calls.map(call => [call[0], (call[1] as RequestInit | undefined)?.method])).toEqual([
      ['/api/v1/pages/page-1/refresh', 'POST'],
      ['/api/v1/pages/page-1/schedule', 'POST'],
      ['/api/v1/pages/page-1/schedule', 'DELETE']
    ]);
    expect((fetchMock.mock.calls[0][1] as RequestInit).body).toBe(JSON.stringify({ model_connection_id: 'c-1', model_id: 'm-1' }));
    expect((fetchMock.mock.calls[1][1] as RequestInit).body).toBe(JSON.stringify({ model_connection_id: 'c-1', model_id: 'm-1' }));
  });

  it('remembers the refresh model per page', () => {
    localStorage.clear();
    const model = { connectionId: 'c-1', modelId: 'm-1' };
    rememberPageRefreshModel('page-1', model);
    expect(pageRefreshModelFor('page-1')).toEqual(model);
    expect(pageRefreshModelFor('page-2')).toBeNull();
    localStorage.clear();
  });

  it('PATCHes auto_apply with the expected revision', async () => {
    const page = { id: 'page-1', parent_id: null, title: 'A page', body_md: '', revision: 1, created_at_ms: 1, updated_at_ms: 1, archived_at_ms: null, auto_apply: true, last_refresh_at_ms: null };
    const fetchMock = vi.fn().mockResolvedValue(response(page));
    vi.stubGlobal('fetch', fetchMock);
    await updatePage('page-1', { auto_apply: true, expected_revision: 1 });
    expect(fetchMock).toHaveBeenCalledWith('/api/v1/pages/page-1', expect.objectContaining({
      method: 'PATCH', body: JSON.stringify({ auto_apply: true, expected_revision: 1 })
    }));
  });
});
