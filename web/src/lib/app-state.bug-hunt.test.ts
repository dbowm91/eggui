import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('./api', async importOriginal => {
  const actual = await importOriginal<typeof import('./api')>();
  return {
    ...actual,
    conversations: vi.fn(),
    conversation: vi.fn(),
    conversationContext: vi.fn(),
    conversationWidgetSnapshots: vi.fn(),
    conversationEvidence: vi.fn(),
    conversationQuestions: vi.fn(),
    getDraft: vi.fn(),
    latestRun: vi.fn(),
    saveDraft: vi.fn(),
    clearDraft: vi.fn(),
    createConversation: vi.fn(),
    startRun: vi.fn(),
    streamRunEvents: vi.fn(),
    searchMessages: vi.fn(),
    searchWeb: vi.fn(),
    fetchEvidence: vi.fn(),
    attachmentMeta: vi.fn(),
    uploadAttachment: vi.fn(),
    retryRun: vi.fn(),
    regenerateMessage: vi.fn()
  };
});

import * as api from './api';
import { app } from './app-state.svelte';
import { router } from './router.svelte';
import { confirmDialog } from './confirm.svelte';
import type {
  Attachment,
  Conversation,
  ConversationDetail,
  Run,
  SearchResult,
  WebEvidence
} from './api';

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => { resolve = res; reject = rej; });
  return { promise, resolve, reject };
}

const conversation = (id: string): Conversation => ({
  id,
  title: 'Chat ' + id,
  created_at_ms: 1,
  updated_at_ms: 1,
  selected_branch_id: 'b1',
  archived: false,
  pinned: false,
  folder_id: null,
  folder_name: null,
  page_id: null
});

const detail = (id: string): ConversationDetail => ({
  conversation: {
    ...conversation(id),
    instructions: null,
    memory_enabled: true,
    model_plugins: true,
    model_ui: true,
    model_web_search: true
  },
  messages: [],
  branches: []
});

const run = (conversationId: string, status: Run['status'] = 'completed'): Run => ({
  id: 'run-1',
  conversation_id: conversationId,
  branch_id: 'b1',
  parent_message_id: 'm-user',
  model_connection_id: 'conn',
  model_id: 'model',
  status,
  last_sequence: 1,
  partial_text: '',
  partial_reasoning: '',
  created_at_ms: 1,
  updated_at_ms: 2
});

const attachment = (id: string): Attachment => ({
  id,
  name: id + '.txt',
  media_type: 'text/plain',
  bytes: 10,
  sha256: 'abc'
});

const evidence = (id: string, overrides: Partial<WebEvidence> = {}): WebEvidence => ({
  id,
  title: 'Source ' + id,
  url: 'https://example.com/' + id,
  snippet: 'Snippet ' + id,
  ...overrides
} as WebEvidence);

const searchResult = (messageId: string): SearchResult => ({
  branch_id: 'b1',
  branch_name: 'Main',
  conversation_id: 'c1',
  conversation_title: 'Chat c1',
  created_at_ms: 1,
  message_id: messageId,
  role: 'user',
  snippet: 'Snippet ' + messageId
});

const submitEvent = () => ({ preventDefault: vi.fn() } as unknown as SubmitEvent);

function hangStreamUntilAbort() {
  vi.mocked(api.streamRunEvents).mockImplementation((_id, _after, signal) => new Promise<number>((_resolve, reject) => {
    signal.addEventListener('abort', () => reject(new Error('aborted')));
  }));
}

beforeEach(() => {
  vi.mocked(api.conversations).mockResolvedValue([]);
  vi.mocked(api.conversation).mockImplementation(async id => detail(id));
  vi.mocked(api.conversationContext).mockRejectedValue(new Error('no context'));
  vi.mocked(api.conversationWidgetSnapshots).mockResolvedValue([]);
  vi.mocked(api.conversationEvidence).mockResolvedValue([]);
  vi.mocked(api.conversationQuestions).mockResolvedValue([]);
  vi.mocked(api.getDraft).mockResolvedValue(null);
  vi.mocked(api.latestRun).mockResolvedValue(null);
  vi.mocked(api.saveDraft).mockResolvedValue(undefined);
  vi.mocked(api.clearDraft).mockResolvedValue(undefined);
  vi.mocked(api.createConversation).mockImplementation(async () => conversation('c-new'));
  vi.mocked(api.startRun).mockImplementation(async id => run(id));
  hangStreamUntilAbort();
  vi.mocked(api.searchMessages).mockResolvedValue([]);
  vi.mocked(api.searchWeb).mockResolvedValue({ results: [], warnings: [] });
  vi.mocked(api.fetchEvidence).mockImplementation(async (_id, evidenceId) => evidence(evidenceId));
  vi.mocked(api.attachmentMeta).mockRejectedValue(new Error('metadata unavailable'));
  router.navigate('/chat');

  app.conversationLease = '';
  app.selectedConversationId = '';
  app.conversationDetail = null;
  app.messageDraft = '';
  app.draftOwnerId = '';
  app.pendingAttachments = [];
  app.activeRun = null;
  app.effectiveContext = null;
  app.editingMessageId = '';
  app.draftFolderId = null;
  app.connections = [];
  app.conversations = [];
  app.selectedConnectionId = '';
  app.selectedModelId = '';
  app.online = false;
  app.mcpConsent = true;
  app.runError = '';
  app.eggsearchEnabled = false;
  app.webSearchQuery = '';
  app.webSearchBusy = false;
  app.webEvidence = [];
  app.webWarnings = [];
  app.selectedEvidenceIds = [];
  app.contextPanel = null;
  app.showArchived = false;
  app.searchQuery = '';
  app.searchResults = [];
  app.searchOffset = 0;
  app.searchHasMore = false;
  app.searchError = '';
  localStorage.clear();
});

afterEach(() => {
  app.clearConversation();
  vi.useRealTimers();
  vi.restoreAllMocks();
  localStorage.clear();
});

function readyToSend(conversationId = 'c1', draft = 'Hello') {
  app.selectedConversationId = conversationId;
  app.conversationDetail = detail(conversationId);
  app.selectedConnectionId = 'conn';
  app.selectedModelId = 'model';
  app.online = true;
  app.messageDraft = draft;
  app.draftOwnerId = conversationId;
}

describe('WB-01 concurrent submits', () => {
  it('sends once and reflects the in-flight state in canSend until the latch releases', async () => {
    readyToSend();
    const pending = deferred<Run>();
    vi.mocked(api.startRun).mockReturnValue(pending.promise);

    const sending = app.sendMessage();
    expect(app.canSend).toBe(false);
    await expect(app.sendMessage()).resolves.toBe(false);
    await expect(app.sendText('Another message')).resolves.toBe(false);
    expect(api.startRun).toHaveBeenCalledTimes(1);

    pending.resolve(run('c1'));
    await expect(sending).resolves.toBe(true);
    expect(api.startRun).toHaveBeenCalledTimes(1);
    expect(api.clearDraft).toHaveBeenCalledTimes(1);

    app.messageDraft = 'Next';
    expect(app.canSend).toBe(true);
  });
});

describe('WB-02 owner snapshots during a pending send', () => {
  it('preserves the newly selected chat draft and attachments without attaching the old run to it', async () => {
    readyToSend('c1', 'Draft for A');
    localStorage.setItem('eggui.draft.c1', 'Draft for A');
    localStorage.setItem('eggui.draft.c2', 'Draft for B');
    localStorage.setItem('eggui.attachments.c2', JSON.stringify([attachment('att-b')]));
    const pending = deferred<Run>();
    vi.mocked(api.startRun).mockReturnValue(pending.promise);

    const sending = app.sendMessage();
    expect(api.startRun).toHaveBeenCalledTimes(1);
    expect(vi.mocked(api.startRun).mock.calls[0][0]).toBe('c1');

    await app.selectConversation('c2');
    expect(app.selectedConversationId).toBe('c2');
    expect(app.messageDraft).toBe('Draft for B');
    expect(app.pendingAttachments.map(item => item.id)).toEqual(['att-b']);

    pending.resolve(run('c1'));
    await expect(sending).resolves.toBe(true);

    expect(app.selectedConversationId).toBe('c2');
    expect(app.messageDraft).toBe('Draft for B');
    expect(app.pendingAttachments.map(item => item.id)).toEqual(['att-b']);
    expect(app.activeRun).toBeNull();
    expect(api.clearDraft).toHaveBeenCalledWith('c1');
    expect(api.clearDraft).not.toHaveBeenCalledWith('c2');
    expect(localStorage.getItem('eggui.draft.c1')).toBeNull();
    expect(localStorage.getItem('eggui.draft.c2')).toBe('Draft for B');
    expect(localStorage.getItem('eggui.attachments.c2')).toContain('att-b');
  });
});

describe('WB-03 draft cleanup failure after run creation', () => {
  it('tracks the created run before cleanup and still reports success', async () => {
    readyToSend();
    vi.mocked(api.startRun).mockResolvedValue(run('c1', 'streaming'));
    const cleanup = deferred<void>();
    vi.mocked(api.clearDraft).mockReturnValue(cleanup.promise);

    const sending = app.sendMessage();
    await vi.waitFor(() => expect(api.clearDraft).toHaveBeenCalledTimes(1));
    // The run is tracked and monitoring before the draft delete resolves.
    expect(app.activeRun?.id).toBe('run-1');
    expect(app.isGenerating).toBe(true);

    cleanup.reject(new Error('draft cleanup failed'));
    await expect(sending).resolves.toBe(true);

    expect(app.activeRun?.id).toBe('run-1');
    expect(app.runError).toBe('');
    expect(app.messageDraft).toBe('');
    expect(app.isGenerating).toBe(true);
    expect(api.streamRunEvents).toHaveBeenCalledTimes(1);
  });
});

describe('WB-04 SSE retry limit', () => {
  it('reaches the interrupted state after repeated stream failures', async () => {
    vi.useFakeTimers();
    app.activeRun = run('c1', 'streaming');
    vi.mocked(api.streamRunEvents).mockRejectedValue(new Error('stream down'));

    const monitoring = app.monitorRun(app.activeRun);
    await vi.advanceTimersByTimeAsync(0);
    for (let attempt = 0; attempt < 9; attempt += 1) {
      await vi.advanceTimersByTimeAsync(400);
    }
    await monitoring;

    expect(api.streamRunEvents).toHaveBeenCalledTimes(9);
    expect(app.activeRun?.status).toBe('interrupted');
    expect(app.runError).toContain('stream down');
  });

  it('resets the consecutive failure count only after a successful stream', async () => {
    vi.useFakeTimers();
    app.activeRun = run('c1', 'streaming');
    for (let attempt = 0; attempt < 8; attempt += 1) {
      vi.mocked(api.streamRunEvents).mockRejectedValueOnce(new Error('stream down'));
    }
    vi.mocked(api.streamRunEvents).mockResolvedValueOnce(1);
    for (let attempt = 0; attempt < 8; attempt += 1) {
      vi.mocked(api.streamRunEvents).mockRejectedValueOnce(new Error('stream down'));
    }

    const monitoring = app.monitorRun(app.activeRun);
    await vi.advanceTimersByTimeAsync(0);
    // Eight failures, one completed stream, then eight more failures: the
    // completed stream resets the count, so the run must stay active.
    for (let attempt = 0; attempt < 15; attempt += 1) {
      await vi.advanceTimersByTimeAsync(400);
    }
    expect(api.streamRunEvents).toHaveBeenCalledTimes(17);
    expect(app.activeRun?.status).toBe('streaming');
    expect(app.runError).toBe('');

    app.activeRun = null;
    await vi.advanceTimersByTimeAsync(400);
    await monitoring;
  });
});

describe('WB-05 web evidence request ownership', () => {
  it('discards a late search response from the previously selected conversation', async () => {
    app.selectedConversationId = 'c1';
    app.conversationDetail = detail('c1');
    app.eggsearchEnabled = true;
    app.webSearchQuery = 'query A';
    const pending = deferred<{ results: WebEvidence[]; warnings: string[] }>();
    vi.mocked(api.searchWeb).mockReturnValue(pending.promise);

    const searching = app.runWebSearch(submitEvent());
    expect(api.searchWeb).toHaveBeenCalledWith('c1', 'query A');
    await app.selectConversation('c2');
    pending.resolve({ results: [evidence('a1')], warnings: ['from A'] });
    await searching;

    expect(app.selectedConversationId).toBe('c2');
    expect(app.webEvidence).toEqual([]);
    expect(app.webWarnings).toEqual([]);
    expect(app.contextPanel).toBeNull();
    expect(app.webSearchBusy).toBe(false);
  });

  it('discards a late fetchWebSource response after switching conversations', async () => {
    app.selectedConversationId = 'c1';
    app.conversationDetail = detail('c1');
    app.webEvidence = [evidence('e1')];
    const pending = deferred<WebEvidence>();
    vi.mocked(api.fetchEvidence).mockReturnValue(pending.promise);

    const fetching = app.fetchWebSource('e1');
    expect(api.fetchEvidence).toHaveBeenCalledWith('c1', 'e1');
    await app.selectConversation('c2');
    pending.resolve(evidence('e1', { content_snapshot: 'late snapshot' }));
    await fetching;

    expect(app.selectedConversationId).toBe('c2');
    expect(app.webEvidence).toEqual([]);
    expect(app.webSearchBusy).toBe(false);
  });
});

describe('WEB-01 upload owner snapshots', () => {
  it('keeps a finished upload for its own chat while another chat is selected', async () => {
    readyToSend('c1', 'Draft A');
    localStorage.setItem('eggui.attachments.c2', JSON.stringify([attachment('att-b')]));
    localStorage.setItem('eggui.draft.c2', 'Draft B');
    app.attachmentUploads = [];
    const pending = deferred<Attachment>();
    vi.mocked(api.uploadAttachment).mockReturnValue(pending.promise);

    const uploading = app.uploadFiles([new File(['hello'], 'a.txt', { type: 'text/plain' })]);
    await vi.waitFor(() => expect(api.uploadAttachment).toHaveBeenCalledTimes(1));
    await app.selectConversation('c2');
    expect(app.pendingAttachments.map(item => item.id)).toEqual(['att-b']);

    pending.resolve(attachment('att-a'));
    await uploading;

    expect(app.selectedConversationId).toBe('c2');
    expect(app.pendingAttachments.map(item => item.id)).toEqual(['att-b']);
    expect(app.attachmentUploads).toEqual([]);
    expect(localStorage.getItem('eggui.attachments.c1')).toContain('att-a');

    await app.selectConversation('c1');
    expect(app.pendingAttachments.map(item => item.id)).toEqual(['att-a']);
  });

  it('does not leave a failed upload row in the newly selected chat', async () => {
    readyToSend('c1', 'Draft A');
    localStorage.setItem('eggui.attachments.c2', JSON.stringify([attachment('att-b')]));
    app.attachmentUploads = [];
    const pending = deferred<Attachment>();
    vi.mocked(api.uploadAttachment).mockReturnValue(pending.promise);

    const uploading = app.uploadFiles([new File(['hello'], 'a.txt', { type: 'text/plain' })]);
    await vi.waitFor(() => expect(api.uploadAttachment).toHaveBeenCalledTimes(1));
    await app.selectConversation('c2');
    pending.reject(new Error('disk full'));
    await uploading;

    expect(app.selectedConversationId).toBe('c2');
    expect(app.pendingAttachments.map(item => item.id)).toEqual(['att-b']);
    expect(app.attachmentUploads).toEqual([]);
    expect(app.runError).toBe('');
  });
});

describe('WEB-03 retry and regenerate ownership', () => {
  it('dedupes a double-clicked retry and ignores a late response from another chat', async () => {
    readyToSend('c1', 'Draft A');
    app.activeRun = run('c1', 'failed');
    const pending = deferred<Run>();
    vi.mocked(api.retryRun).mockReturnValue(pending.promise);

    const retrying = app.retryLastRun();
    expect(app.submitting).toBe(true);
    await expect(app.retryLastRun()).resolves.toBeUndefined();
    expect(api.retryRun).toHaveBeenCalledTimes(1);
    expect(api.retryRun).toHaveBeenCalledWith('run-1');

    await app.selectConversation('c2');
    pending.resolve({ ...run('c1', 'streaming'), id: 'run-2' });
    await retrying;

    expect(app.selectedConversationId).toBe('c2');
    expect(app.activeRun).toBeNull();
    expect(app.submitting).toBe(false);
  });

  it('dedupes a double-clicked regenerate and keeps the new chat state on a late response', async () => {
    readyToSend('c1', 'Draft A');
    const pending = deferred<Run>();
    vi.mocked(api.regenerateMessage).mockReturnValue(pending.promise);

    const regenerating = app.regenerate('m-user');
    await expect(app.regenerate('m-user')).resolves.toBeUndefined();
    expect(api.regenerateMessage).toHaveBeenCalledTimes(1);
    expect(app.submitting).toBe(true);

    await app.selectConversation('c2');
    pending.resolve({ ...run('c1', 'streaming'), id: 'run-3' });
    await regenerating;

    expect(app.selectedConversationId).toBe('c2');
    expect(app.activeRun).toBeNull();
    expect(app.submitting).toBe(false);
  });
});

describe('WEB-08 widget send drafts and owner', () => {
  it('warns that the widget message replaces an existing draft', async () => {
    readyToSend('c1', 'My unfinished draft');
    const confirm = deferred<boolean>();
    const ask = vi.spyOn(confirmDialog, 'ask').mockReturnValue(confirm.promise);
    const pending = deferred<Run>();
    vi.mocked(api.startRun).mockReturnValue(pending.promise);

    const sending = app.sendWidgetText('Widget message');
    await vi.waitFor(() => expect(ask).toHaveBeenCalledTimes(1));
    expect(ask.mock.calls[0][0].message).toContain('replaces the draft already in the composer');
    expect(ask.mock.calls[0][0].message).toContain('Widget message');
    confirm.resolve(true);
    await vi.waitFor(() => expect(api.startRun).toHaveBeenCalledTimes(1));
    pending.resolve(run('c1'));
    await expect(sending).resolves.toBe(true);
    expect(app.messageDraft).toBe('');
  });

  it('does not overwrite the new chat when the owner switches during confirmation', async () => {
    readyToSend('c1', 'Draft A');
    localStorage.setItem('eggui.draft.c2', 'Draft B');
    const confirm = deferred<boolean>();
    vi.spyOn(confirmDialog, 'ask').mockReturnValue(confirm.promise);

    const sending = app.sendWidgetText('Widget message');
    await app.selectConversation('c2');
    const ownerAfterSwitch = app.draftOwnerId;
    confirm.resolve(true);
    await expect(sending).resolves.toBe(false);

    expect(api.startRun).not.toHaveBeenCalled();
    expect(app.selectedConversationId).toBe('c2');
    expect(app.messageDraft).toBe('Draft B');
    expect(app.draftOwnerId).toBe(ownerAfterSwitch);
  });

  it('restores the typed draft when the widget send fails', async () => {
    readyToSend('c1', 'Keep this text');
    vi.spyOn(confirmDialog, 'ask').mockResolvedValue(true);
    vi.mocked(api.startRun).mockRejectedValueOnce(new Error('server offline'));

    await expect(app.sendWidgetText('Widget message')).resolves.toBe(false);

    expect(app.messageDraft).toBe('Keep this text');
    expect(app.draftOwnerId).toBe('c1');
    expect(app.runError).toContain('server offline');
  });
});

describe('WB-06 history search generations', () => {
  it('keeps only the latest query when responses arrive out of order', async () => {
    const first = deferred<SearchResult[]>();
    const second = deferred<SearchResult[]>();
    vi.mocked(api.searchMessages).mockImplementation(async query => query === 'alpha' ? first.promise : second.promise);

    app.searchQuery = 'alpha';
    const searchA = app.searchHistory();
    app.searchQuery = 'beta';
    const searchB = app.searchHistory();

    second.resolve([searchResult('beta-1')]);
    await searchB;
    expect(app.searchResults.map(item => item.message_id)).toEqual(['beta-1']);

    first.resolve([searchResult('alpha-1')]);
    await searchA;
    expect(app.searchResults.map(item => item.message_id)).toEqual(['beta-1']);
    expect(api.searchMessages).toHaveBeenNthCalledWith(1, 'alpha', 0, false);
    expect(api.searchMessages).toHaveBeenNthCalledWith(2, 'beta', 0, false);
  });

  it('pages the query and archive scope that produced the results and ignores stale paging', async () => {
    const firstPage = Array.from({ length: 20 }, (_, index) => searchResult('a' + index));
    vi.mocked(api.searchMessages).mockResolvedValueOnce(firstPage);
    app.searchQuery = 'alpha';
    app.showArchived = true;
    await app.searchHistory();
    expect(api.searchMessages).toHaveBeenLastCalledWith('alpha', 0, true);
    expect(app.searchHasMore).toBe(true);

    const paging = deferred<SearchResult[]>();
    vi.mocked(api.searchMessages).mockReturnValueOnce(paging.promise);
    const more = app.moreSearchResults();
    app.searchQuery = 'typed but not submitted';
    app.showArchived = false;
    const newer = deferred<SearchResult[]>();
    vi.mocked(api.searchMessages).mockReturnValueOnce(newer.promise);
    const latest = app.searchHistory();
    newer.resolve([searchResult('beta-1')]);
    await latest;
    expect(api.searchMessages).toHaveBeenLastCalledWith('typed but not submitted', 0, false);

    paging.resolve([searchResult('a20')]);
    await more;
    expect(app.searchResults.map(item => item.message_id)).toEqual(['beta-1']);
    expect(app.searchOffset).toBe(0);
  });

  it('uses the captured query and archive scope for paging after the input changes', async () => {
    const firstPage = Array.from({ length: 20 }, (_, index) => searchResult('a' + index));
    vi.mocked(api.searchMessages).mockResolvedValueOnce(firstPage);
    app.searchQuery = 'alpha';
    app.showArchived = true;
    await app.searchHistory();

    vi.mocked(api.searchMessages).mockResolvedValueOnce([searchResult('a20')]);
    app.searchQuery = 'later input';
    app.showArchived = false;
    await app.moreSearchResults();

    expect(api.searchMessages).toHaveBeenLastCalledWith('alpha', 20, true);
    expect(app.searchResults.map(item => item.message_id)).toContain('a20');
    expect(app.searchOffset).toBe(20);
  });
});
