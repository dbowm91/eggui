import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('./api', async importOriginal => {
  const actual = await importOriginal<typeof import('./api')>();
  return {
    ...actual,
    conversations: vi.fn(),
    conversation: vi.fn(),
    conversationWidgetSnapshots: vi.fn(),
    conversationEvidence: vi.fn(),
    conversationQuestions: vi.fn(),
    getDraft: vi.fn(),
    latestRun: vi.fn(),
    saveDraft: vi.fn()
  };
});

import * as api from './api';
import { toasts } from './toasts.svelte';
import { app } from './app-state.svelte';
import type { Conversation, ConversationDetail } from './api';

const conversation = (overrides: Partial<Conversation> = {}): Conversation => ({
  id: 'c1',
  title: 'First chat',
  created_at_ms: 1,
  updated_at_ms: 10,
  selected_branch_id: 'b1',
  archived: false,
  pinned: false,
  folder_id: null,
  folder_name: null,
  page_id: null,
  ...overrides
});

const detail = (id: string): ConversationDetail => ({
  conversation: {
    ...conversation({ id }),
    instructions: null,
    memory_enabled: true,
    model_plugins: true,
    model_ui: true,
    model_web_search: true
  },
  messages: [],
  branches: []
});

beforeEach(() => {
  vi.mocked(api.conversations).mockResolvedValue([]);
  vi.mocked(api.conversation).mockImplementation(async id => detail(id));
  vi.mocked(api.conversationWidgetSnapshots).mockResolvedValue([]);
  vi.mocked(api.conversationEvidence).mockResolvedValue([]);
  vi.mocked(api.conversationQuestions).mockResolvedValue([]);
  vi.mocked(api.getDraft).mockResolvedValue(null);
  vi.mocked(api.latestRun).mockResolvedValue(null);
  vi.mocked(api.saveDraft).mockResolvedValue(undefined);
  app.selectedConversationId = '';
  app.conversationDetail = null;
  app.messageDraft = '';
  app.draftOwnerId = '';
  localStorage.clear();
});

afterEach(() => {
  app.selectedConversationId = '';
  app.conversationDetail = null;
  app.messageDraft = '';
  app.draftOwnerId = '';
  localStorage.clear();
  vi.restoreAllMocks();
});

describe('composer drafts', () => {
  it('keeps text the owner typed before the conversation was selected', async () => {
    // The owner types into the composer as the chat opens, before the route
    // has selected it. Nothing stored the draft, and the load must not treat
    // the empty composer as permission to replace what they wrote.
    app.messageDraft = 'Hello, this is the first message.';
    app.saveDraftValue('Hello, this is the first message.');

    await app.selectConversation('c1');

    expect(app.messageDraft).toBe('Hello, this is the first message.');
    expect(app.draftOwnerId).toBe('c1');
  });

  it('keeps text the owner typed while the conversation was loading', async () => {
    app.selectedConversationId = 'c1';
    app.messageDraft = 'Typed while loading.';
    app.saveDraftValue('Typed while loading.');

    await app.selectConversation('c1');

    expect(app.messageDraft).toBe('Typed while loading.');
  });

  it('restores the stored draft when the owner has typed nothing', async () => {
    localStorage.setItem('eggui.draft.c1', 'Stored locally.');
    vi.mocked(api.getDraft).mockResolvedValue({
      conversation_id: 'c1',
      content: 'Stored on the server.',
      updated_at_ms: 5
    });

    await app.selectConversation('c1');

    expect(app.messageDraft).toBe('Stored on the server.');
  });

  it('reports nothing when the chat is closed while it loads', async () => {
    // The load outlives the chat: a route change closes the conversation while
    // the stored draft is still in flight. The late result must not be read
    // from the detail field, which is null by then.
    let release!: (value: null) => void;
    vi.mocked(api.getDraft).mockImplementation(() => new Promise<null>(resolve => { release = resolve; }));
    toasts.clear();
    app.selectedConversationId = 'c1';

    const loading = app.selectConversation('c1');
    await vi.waitFor(() => expect(release).toBeTypeOf('function'));

    app.clearConversation();
    release(null);
    await loading;

    expect(toasts.items.filter(item => item.kind === 'error')).toEqual([]);
    expect(app.selectedConversationId).toBe('');
  });

  it('gives each conversation its own draft', async () => {
    localStorage.setItem('eggui.draft.c2', 'Second chat text.');
    app.selectedConversationId = 'c1';
    app.messageDraft = 'First chat text.';
    app.saveDraftValue('First chat text.');

    await app.selectConversation('c2');

    expect(app.messageDraft).toBe('Second chat text.');
    expect(localStorage.getItem('eggui.draft.c1')).toBe('First chat text.');
  });
});
