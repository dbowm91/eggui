import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';

vi.mock('../../space-api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../space-api')>();
  return {
    ...actual,
    createPageChat: vi.fn(),
    getPage: vi.fn(),
    listPageChats: vi.fn(),
    listPageRevisions: vi.fn(),
    listPageWatches: vi.fn(),
    listPages: vi.fn(),
    restorePageRevision: vi.fn()
  };
});

vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return { ...actual, patchConversation: vi.fn() };
});

import * as api from '../../space-api';
import * as chatApi from '../../api';
import { app } from '../../app-state.svelte';
import { spaceState } from '../../space-state.svelte';
import type { Run } from '../../api';
import PageAgentPane from './PageAgentPane.svelte';
import type { PageChatSummary, PageDetail } from '../../space-api';

const chat: PageChatSummary = { id: 'page-chat-1', title: 'Page chat', created_at_ms: 1, updated_at_ms: 1 };

const page: PageDetail = {
  id: 'page-1', parent_id: null, title: 'Draft page', body_md: 'Base body', revision: 1,
  created_at_ms: 1, updated_at_ms: 1, archived_at_ms: null, auto_apply: false,
  last_refresh_at_ms: null, path: [], assets: []
};

const run: Run = {
  id: 'run-1',
  conversation_id: 'page-chat-1',
  branch_id: 'b1',
  parent_message_id: null,
  model_connection_id: 'conn',
  model_id: 'model',
  status: 'completed',
  last_sequence: 1,
  partial_text: '',
  partial_reasoning: '',
  created_at_ms: 1,
  updated_at_ms: 2
};

function renderPane(props: Record<string, unknown> = {}) {
  return render(PageAgentPane, { props: { pageId: 'page-1', onClose: vi.fn(), ...props } });
}

async function openPane() {
  const input = await screen.findByRole('textbox', { name: 'Message the agent about this page' });
  return input as HTMLTextAreaElement;
}

beforeEach(() => {
  spaceState.current = { ...page };
  spaceState.draftTitle = page.title;
  spaceState.draftBody = page.body_md;
  spaceState.draftBaseBody = page.body_md;
  spaceState.error = '';
  spaceState.conflict = null;
  spaceState.headNotice = '';

  vi.mocked(api.createPageChat).mockReset().mockResolvedValue(chat);
  vi.mocked(api.getPage).mockReset().mockResolvedValue({ ...page });
  vi.mocked(api.listPageChats).mockReset().mockResolvedValue([]);
  vi.mocked(api.listPageRevisions).mockReset().mockResolvedValue([]);
  vi.mocked(api.listPageWatches).mockReset().mockResolvedValue([]);
  vi.mocked(api.listPages).mockReset().mockResolvedValue([page]);
  vi.mocked(api.restorePageRevision).mockReset().mockResolvedValue({ ...page, revision: 3 });
  vi.mocked(chatApi.patchConversation).mockReset().mockResolvedValue(undefined);

  app.selectedConversationId = '';
  app.conversationLease = '';
  app.messageDraft = '';
  app.draftOwnerId = '';
  app.activeRun = null;
  app.runError = '';

  vi.spyOn(app, 'selectConversation').mockImplementation(async (id: string) => {
    app.selectedConversationId = id;
  });
  vi.spyOn(app, 'refreshCurrentConversation').mockResolvedValue(undefined);
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  spaceState.current = null;
  spaceState.draftBody = '';
  spaceState.draftBaseBody = '';
  app.selectedConversationId = '';
  app.conversationLease = '';
  app.messageDraft = '';
  app.draftOwnerId = '';
  app.activeRun = null;
});

describe('Space M007 agent pane', () => {
  it('creates the page chat on first use and holds the selection', async () => {
    renderPane();
    await openPane();

    expect(api.createPageChat).toHaveBeenCalledWith('page-1');
    expect(app.selectedConversationId).toBe('page-chat-1');
    expect(app.conversationLease).toBe('page-chat-1');
  });

  it('reuses the page chat the page already has', async () => {
    vi.mocked(api.listPageChats).mockResolvedValue([chat]);
    renderPane();
    await openPane();

    expect(api.createPageChat).not.toHaveBeenCalled();
    expect(app.selectedConversationId).toBe('page-chat-1');
  });

  it('keeps the chat composer draft out of the pane', async () => {
    app.messageDraft = 'chat words';
    app.draftOwnerId = 'chat-before';
    renderPane();
    const input = await openPane();

    await fireEvent.input(input, { target: { value: 'pane words' } });

    expect(input.value).toBe('pane words');
    expect(app.messageDraft).toBe('chat words');
    expect(app.draftOwnerId).toBe('chat-before');
  });

  it('sends the pane text without clearing the chat draft', async () => {
    const sendText = vi.spyOn(app, 'sendText').mockResolvedValue(true);
    app.messageDraft = 'chat words';
    app.draftOwnerId = 'chat-before';
    renderPane();
    const input = await openPane();

    await fireEvent.input(input, { target: { value: 'add a section' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Send' }));

    expect(sendText).toHaveBeenCalledWith('add a section');
    expect(app.messageDraft).toBe('chat words');
  });

  it('writes the change rule into the page chat instructions', async () => {
    renderPane();
    await openPane();

    await waitFor(() => expect(chatApi.patchConversation).toHaveBeenCalled());
    const [id, body] = vi.mocked(chatApi.patchConversation).mock.calls[0];
    expect(id).toBe('page-chat-1');
    expect(String(body.instructions)).toContain('must produce a proposal, not a write');
  });

  it('shows the receipt with the author, the revision and the diff, and undoes the write', async () => {
    vi.spyOn(app, 'sendText').mockResolvedValue(true);
    vi.mocked(api.getPage).mockResolvedValue({ ...page, revision: 2, body_md: 'Base body\nAdded by the agent.' });
    renderPane();
    const input = await openPane();

    await fireEvent.input(input, { target: { value: 'add a section' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Send' }));
    app.activeRun = { ...run };

    await screen.findByText(/wrote revision 2, from revision 1/);
    expect(screen.getByText('Added by the agent.')).toBeTruthy();

    await fireEvent.click(screen.getByRole('button', { name: 'Undo' }));

    expect(api.restorePageRevision).toHaveBeenCalledWith('page-1', 1, 2);
    await waitFor(() => expect(screen.getByText('The write was undone')).toBeTruthy());
  });

  it('says the agent answered without changing the page', async () => {
    vi.spyOn(app, 'sendText').mockResolvedValue(true);
    renderPane();
    const input = await openPane();

    await fireEvent.input(input, { target: { value: 'what does this page say' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Send' }));
    app.activeRun = { ...run };

    await screen.findByText('The agent answered without changing the page');
    expect(screen.queryByRole('button', { name: 'Undo' })).toBeNull();
  });

  it('gives the conversation back when the pane closes', async () => {
    app.selectedConversationId = 'chat-before';
    app.messageDraft = 'chat words';
    app.draftOwnerId = 'chat-before';
    const { unmount } = renderPane();
    await openPane();
    expect(app.selectedConversationId).toBe('page-chat-1');

    unmount();

    await waitFor(() => expect(app.selectedConversationId).toBe('chat-before'));
    expect(app.messageDraft).toBe('chat words');
    expect(app.conversationLease).toBe('');
  });

  it('offers a stop while a run is generating', async () => {
    app.activeRun = { ...run, status: 'streaming' };
    renderPane();
    await openPane();

    expect(screen.getByRole('button', { name: 'Stop' })).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Send' })).toBeNull();
  });
});
