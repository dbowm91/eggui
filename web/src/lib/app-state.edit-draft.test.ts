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
    editMessage: vi.fn(),
    generateFromMessage: vi.fn(),
    streamRunEvents: vi.fn(),
    patchConversation: vi.fn()
  };
});

import * as api from './api';
import { app } from './app-state.svelte';
import { router } from './router.svelte';
import { confirmDialog } from './confirm.svelte';
import { toasts } from './toasts.svelte';
import type { Branch, Conversation, ConversationDetail, Run } from './api';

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
});

function ready(conversationId = 'c1', draft = '') {
  app.selectedConversationId = conversationId;
  app.conversationDetail = detail(conversationId);
  app.selectedConnectionId = 'conn';
  app.selectedModelId = 'model';
  app.online = true;
  app.messageDraft = draft;
  app.draftOwnerId = draft ? conversationId : '';
}

function fillEditMock() {
  vi.mocked(api.conversation).mockImplementation(async id => detail(id));
  vi.mocked(api.conversationWidgetSnapshots).mockResolvedValue([]);
  vi.mocked(api.conversationEvidence).mockResolvedValue([]);
  vi.mocked(api.editMessage).mockResolvedValue({
    id: 'branch-2',
    conversation_id: 'c1',
    name: 'Main',
    tip_message_id: 'm-edit'
  } as unknown as Branch);
  vi.mocked(api.generateFromMessage).mockResolvedValue(run('c1'));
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
  vi.mocked(api.streamRunEvents).mockResolvedValue(0);
  vi.mocked(api.patchConversation).mockResolvedValue(undefined);
  fillEditMock();
  router.navigate('/chat');

  app.conversationLease = '';
  app.selectedConversationId = '';
  app.conversationDetail = null;
  app.messageDraft = '';
  app.draftOwnerId = '';
  app.editingMessageId = '';
  app.pendingAttachments = [];
  app.activeRun = null;
  app.effectiveContext = null;
  app.draftFolderId = null;
  app.connections = [];
  app.conversations = [];
  app.selectedConnectionId = '';
  app.selectedModelId = '';
  app.online = false;
  app.runError = '';
  app.editingTitle = false;
  app.titleDraft = '';
  localStorage.clear();
  toasts.clear();
});

afterEach(() => {
  app.clearConversation();
  vi.useRealTimers();
  confirmDialog.cancel();
  vi.restoreAllMocks();
  toasts.clear();
  localStorage.clear();
});

describe('editing a past prompt preserves the unsent draft (C5-W5)', () => {
  it('restores the original draft on cancel even after the owner typed during the edit', async () => {
    ready('c1', 'My unsent draft');
    localStorage.setItem('eggui.draft.c1', 'My unsent draft');

    await app.editPrompt('m1', 'Old prompt');
    expect(app.editingMessageId).toBe('m1');
    expect(app.messageDraft).toBe('Old prompt');

    // Typing during the edit overwrites the stored draft.
    app.messageDraft = 'Old prompt plus typing';
    app.saveDraftValue(app.messageDraft);
    expect(localStorage.getItem('eggui.draft.c1')).toBe('Old prompt plus typing');

    app.cancelEdit();
    expect(app.editingMessageId).toBe('');
    expect(app.messageDraft).toBe('My unsent draft');
    expect(app.draftOwnerId).toBe('c1');
    expect(localStorage.getItem('eggui.draft.c1')).toBe('My unsent draft');
  });

  it('schedules a server draft save with the restored draft after cancel', async () => {
    vi.useFakeTimers();
    ready('c1', 'Keep me around');
    localStorage.setItem('eggui.draft.c1', 'Keep me around');

    await app.editPrompt('m1', 'Old prompt');
    app.messageDraft = 'Typing during edit';
    app.saveDraftValue(app.messageDraft);
    app.cancelEdit();
    await vi.advanceTimersByTimeAsync(300);
    expect(vi.mocked(api.saveDraft)).toHaveBeenLastCalledWith('c1', 'Keep me around');
  });

  it('restores the pre-edit draft under its own chat when switching chats mid-edit', async () => {
    ready('c1', 'Draft for c1');
    localStorage.setItem('eggui.draft.c1', 'Draft for c1');
    localStorage.setItem('eggui.draft.c2', 'Draft for c2');

    await app.editPrompt('m1', 'Old prompt');
    await app.selectConversation('c2');
    expect(app.selectedConversationId).toBe('c2');
    expect(app.messageDraft).toBe('Draft for c2');
    expect(app.editingMessageId).toBe('');
    expect(localStorage.getItem('eggui.draft.c1')).toBe('Draft for c1');
    expect(localStorage.getItem('eggui.draft.c2')).toBe('Draft for c2');
  });

  it('restores the pre-edit draft after a successful edit submit while starting the run', async () => {
    ready('c1', 'Unsent draft');
    localStorage.setItem('eggui.draft.c1', 'Unsent draft');

    await app.editPrompt('m1', 'Edited prompt');
    await expect(app.sendMessage()).resolves.toBe(true);
    expect(vi.mocked(api.editMessage)).toHaveBeenCalledWith('c1', 'm1', 'Edited prompt', undefined);
    expect(vi.mocked(api.generateFromMessage)).toHaveBeenCalledWith('m-edit', 'conn', 'model', null);
    expect(app.editingMessageId).toBe('');
    expect(app.messageDraft).toBe('Unsent draft');
    expect(app.draftOwnerId).toBe('c1');
    expect(localStorage.getItem('eggui.draft.c1')).toBe('Unsent draft');
    expect(vi.mocked(api.clearDraft)).not.toHaveBeenCalled();
  });

  it('keeps the restored draft when it equals the submitted edit text', async () => {
    ready('c1', 'Same text');
    localStorage.setItem('eggui.draft.c1', 'Same text');

    await app.editPrompt('m1', 'Same text');
    await expect(app.sendMessage()).resolves.toBe(true);
    expect(app.messageDraft).toBe('Same text');
    expect(app.draftOwnerId).toBe('c1');
    expect(localStorage.getItem('eggui.draft.c1')).toBe('Same text');
  });

  it('still clears the draft after an ordinary send', async () => {
    ready('c1', 'Another message');
    localStorage.setItem('eggui.draft.c1', 'Another message');

    await expect(app.sendMessage()).resolves.toBe(true);
    expect(app.messageDraft).toBe('');
    expect(app.draftOwnerId).toBe('');
    expect(localStorage.getItem('eggui.draft.c1')).toBeNull();
    expect(vi.mocked(api.clearDraft)).toHaveBeenCalledWith('c1');
    expect(vi.mocked(api.startRun)).toHaveBeenCalledTimes(1);
  });

  it('does not restore a draft across clearConversation', async () => {
    ready('c1', 'Draft to drop');
    localStorage.setItem('eggui.draft.c1', 'Draft to drop');

    await app.editPrompt('m1', 'Old prompt');
    app.clearConversation();
    expect(app.messageDraft).toBe('');
    expect(app.editingMessageId).toBe('');
    expect(localStorage.getItem('eggui.draft.c1')).toBe('Draft to drop');
    app.messageDraft = 'Fresh chat';
    app.draftOwnerId = '';
    expect(app.messageDraft).toBe('Fresh chat');
  });
});
