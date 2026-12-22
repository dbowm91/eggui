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
    startRun: vi.fn()
  };
});

import * as api from './api';
import { app } from './app-state.svelte';
import { router } from './router.svelte';
import { confirmDialog } from './confirm.svelte';
import type { Conversation, ConversationDetail, Run } from './api';

const detail = (id: string): ConversationDetail => ({
  conversation: {
    id,
    title: 'Routed chat',
    created_at_ms: 1,
    updated_at_ms: 1,
    selected_branch_id: 'b1',
    archived: false,
    pinned: false,
    folder_id: null,
    folder_name: null,
    page_id: null,
    instructions: null,
    memory_enabled: true,
    model_plugins: true,
    model_ui: true,
    model_web_search: true
  },
  messages: [],
  branches: []
});

const created = (id: string): Conversation => ({
  id,
  title: 'New chat',
  created_at_ms: 1,
  updated_at_ms: 1,
  selected_branch_id: 'b1',
  archived: false,
  pinned: false,
  folder_id: null,
  folder_name: null,
  page_id: null
} as unknown as Conversation);

const run = (conversationId: string): Run => ({
  id: 'run-1',
  conversation_id: conversationId,
  branch_id: 'b1',
  parent_message_id: 'm-user',
  model_connection_id: 'conn',
  model_id: 'model',
  status: 'completed',
  last_sequence: 1,
  partial_text: '',
  partial_reasoning: '',
  created_at_ms: 1,
  updated_at_ms: 2
} as unknown as Run);

beforeEach(() => {
  vi.mocked(api.conversations).mockResolvedValue([]);
  vi.mocked(api.conversation).mockImplementation(async id => detail(id));
  vi.mocked(api.conversationContext).mockRejectedValue(new Error('no measurement'));
  vi.mocked(api.conversationWidgetSnapshots).mockResolvedValue([]);
  vi.mocked(api.conversationEvidence).mockResolvedValue([]);
  vi.mocked(api.conversationQuestions).mockResolvedValue([]);
  vi.mocked(api.getDraft).mockResolvedValue(null);
  vi.mocked(api.latestRun).mockResolvedValue(null);
  vi.mocked(api.saveDraft).mockResolvedValue(undefined);
  vi.mocked(api.clearDraft).mockResolvedValue(undefined);
  vi.mocked(api.createConversation).mockImplementation(async () => created('c-new'));
  vi.mocked(api.startRun).mockImplementation(async id => run(id));

  app.selectedConversationId = '';
  app.conversationDetail = null;
  app.messageDraft = '';
  app.pendingAttachments = [];
  app.activeRun = null;
  app.effectiveContext = null;
  app.selectedConnectionId = 'conn';
  app.selectedModelId = 'model';
  app.online = true;
  app.draftFolderId = null;
  localStorage.clear();
});

afterEach(() => {
  app.selectedConversationId = '';
  app.conversationDetail = null;
  app.messageDraft = '';
  app.pendingAttachments = [];
  app.activeRun = null;
  app.effectiveContext = null;
  app.selectedConnectionId = '';
  app.selectedModelId = '';
  app.online = false;
  app.draftFolderId = null;
  localStorage.clear();
  vi.restoreAllMocks();
});

describe('Chat M021 — the first message follows the route', () => {
  it('sends into the conversation the route names and makes no second conversation', async () => {
    // The route names a conversation the app has not bound yet: the owner
    // sends before the route has been applied. The message must reach the
    // routed conversation, and the client must not make a conversation for
    // itself on the way.
    router.navigate('/chat/c-routed');
    app.messageDraft = 'Hello, this is the first message.';

    await app.sendMessage();

    expect(api.createConversation).not.toHaveBeenCalled();
    expect(api.startRun).toHaveBeenCalledTimes(1);
    expect(vi.mocked(api.startRun).mock.calls[0][0]).toBe('c-routed');
    expect(app.selectedConversationId).toBe('c-routed');
  });

  it('still makes a conversation when the route names none', async () => {
    // A genuine new chat: the route is #/chat with no conversation, so the
    // first message creates the conversation as it always did.
    router.navigate('/chat');
    app.messageDraft = 'Hello, this is the first message.';

    await app.sendMessage();

    expect(api.createConversation).toHaveBeenCalledTimes(1);
    expect(api.startRun).toHaveBeenCalledTimes(1);
    expect(vi.mocked(api.startRun).mock.calls[0][0]).toBe('c-new');
  });

  it('still makes a conversation for a folder draft', async () => {
    // A project draft is an explicit "new chat in this folder": it makes a
    // conversation even when the route still names the conversation the owner
    // came from.
    router.navigate('/chat/c-routed');
    app.draftFolderId = 'f1';
    app.messageDraft = 'Hello, this is the first message.';

    await app.sendMessage();

    expect(api.createConversation).toHaveBeenCalledTimes(1);
    expect(vi.mocked(api.startRun).mock.calls[0][0]).toBe('c-new');
  });

  it('publishes the route as soon as it navigates', () => {
    // The address bar already holds the new path, so a caller that reads the
    // route straight after navigating must see the route it asked for.
    router.navigate('/chat/c-routed');
    expect(router.route).toEqual({ name: 'chat', conversationId: 'c-routed' });
  });
});

describe('widget text sends', () => {
  beforeEach(() => {
    app.selectedConversationId = 'c1';
    app.editingMessageId = '';
  });

  it('sends confirmed text and returns true only after the send succeeds', async () => {
    vi.spyOn(confirmDialog, 'ask').mockResolvedValue(true);

    await expect(app.sendWidgetText('Hello from the widget')).resolves.toBe(true);

    expect(api.startRun).toHaveBeenCalledTimes(1);
    expect(vi.mocked(api.startRun).mock.calls[0][0]).toBe('c1');
    expect(app.messageDraft).toBe('');
  });

  it('returns false when the owner declines confirmation', async () => {
    vi.spyOn(confirmDialog, 'ask').mockResolvedValue(false);

    await expect(app.sendWidgetText('Do not send')).resolves.toBe(false);

    expect(api.startRun).not.toHaveBeenCalled();
  });

  it('returns false when confirmation rejects', async () => {
    vi.spyOn(confirmDialog, 'ask').mockRejectedValue(new Error('dialog failed'));

    await expect(app.sendWidgetText('Do not send')).resolves.toBe(false);

    expect(api.startRun).not.toHaveBeenCalled();
  });

  it('returns false and does not ask when the text exceeds the size limit', async () => {
    app.effectiveContext = { max_message_bytes: 5 } as never;
    const ask = vi.spyOn(confirmDialog, 'ask').mockResolvedValue(true);

    await expect(app.sendWidgetText('too long')).resolves.toBe(false);

    expect(ask).not.toHaveBeenCalled();
    expect(api.startRun).not.toHaveBeenCalled();
    expect(app.runError).toContain('longer than the limit');
  });

  it('returns false when the send fails', async () => {
    vi.spyOn(confirmDialog, 'ask').mockResolvedValue(true);
    vi.mocked(api.startRun).mockRejectedValueOnce(new Error('server offline'));

    await expect(app.sendWidgetText('Hello from the widget')).resolves.toBe(false);

    expect(app.runError).toContain('server offline');
  });
});
