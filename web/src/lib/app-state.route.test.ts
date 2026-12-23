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
    selectBranch: vi.fn()
  };
});

import * as api from './api';
import { app } from './app-state.svelte';
import { router } from './router.svelte';
import { confirmDialog } from './confirm.svelte';
import type { Connection, Conversation, ConversationDetail, Model, Run } from './api';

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

const run = (conversationId: string, connectionId = 'conn', modelId = 'model'): Run => ({
  id: 'run-1',
  conversation_id: conversationId,
  branch_id: 'b1',
  parent_message_id: 'm-user',
  model_connection_id: connectionId,
  model_id: modelId,
  status: 'completed',
  last_sequence: 1,
  partial_text: '',
  partial_reasoning: '',
  created_at_ms: 1,
  updated_at_ms: 2
} as unknown as Run);

const connection = (id: string): Connection => ({
  id,
  name: id,
  base_url: 'http://127.0.0.1:11434/v1',
  models_url: null,
  authentication_configured: true,
  send_opencode_session: false
});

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
  vi.mocked(api.selectBranch).mockResolvedValue(undefined);

  app.selectedConversationId = '';
  app.conversationDetail = null;
  app.messageDraft = '';
  app.pendingAttachments = [];
  app.activeRun = null;
  app.effectiveContext = null;
  app.defaultModel = '';
  app.connections = [];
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
  app.defaultModel = '';
  app.connections = [];
  app.selectedConnectionId = '';
  app.selectedModelId = '';
  app.online = false;
  app.draftFolderId = null;
  localStorage.clear();
  vi.unstubAllGlobals();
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

describe('default model and project-memory navigation', () => {
  it('updates the open chat and persists a chosen default model', () => {
    const provider = connection('conn-default');
    app.connections = [provider];
    app.selectedConversationId = 'c-open';
    app.conversationDetail = detail('c-open');
    app.selectedConnectionId = 'conn-old';
    app.selectedModelId = 'old-model';

    app.chooseDefault(provider, { id: 'model-next' } as Model);

    expect(app.selectedConnectionId).toBe('conn-default');
    expect(app.selectedModelId).toBe('model-next');
    expect(app.defaultModel).toBe('conn-default:model-next');
    expect(localStorage.getItem('eggui.defaultModel')).toBe('conn-default:model-next');
  });

  it('uses the saved default for a conversation with no run model', async () => {
    app.connections = [connection('conn-default')];
    app.defaultModel = 'conn-default:default-model';
    app.selectedConnectionId = 'conn-old';
    app.selectedModelId = 'old-model';
    vi.mocked(api.latestRun).mockResolvedValueOnce(null);

    await app.selectConversation('c-no-run');

    expect(app.selectedConnectionId).toBe('conn-default');
    expect(app.selectedModelId).toBe('default-model');
  });

  it('restores a conversation run model instead of replacing it with the default', async () => {
    app.connections = [connection('conn-default'), connection('conn-run')];
    app.defaultModel = 'conn-default:default-model';
    vi.mocked(api.latestRun).mockResolvedValueOnce(run('c-run', 'conn-run', 'run-model'));

    await app.selectConversation('c-run');

    expect(app.selectedConnectionId).toBe('conn-run');
    expect(app.selectedModelId).toBe('run-model');
  });

  it('restores the selected branch run model', async () => {
    app.connections = [connection('conn-default'), connection('conn-run')];
    app.defaultModel = 'conn-default:default-model';
    app.selectedConversationId = 'c-branch';
    app.conversationDetail = detail('c-branch');
    vi.mocked(api.latestRun).mockResolvedValueOnce(run('c-branch', 'conn-run', 'branch-model'));

    await app.activateBranch('branch-2');

    expect(api.selectBranch).toHaveBeenCalledWith('c-branch', 'branch-2');
    expect(app.selectedConnectionId).toBe('conn-run');
    expect(app.selectedModelId).toBe('branch-model');
  });

  it('navigates project memory settings to the memory tab', async () => {
    const navigate = vi.spyOn(router, 'navigate');
    vi.stubGlobal('requestAnimationFrame', vi.fn());

    await app.openMemorySettings('folder-1');

    expect(navigate).toHaveBeenCalledWith('/settings/memory');
    expect(requestAnimationFrame).toHaveBeenCalledTimes(1);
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
