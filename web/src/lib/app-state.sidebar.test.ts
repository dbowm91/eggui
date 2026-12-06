import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('./api', async importOriginal => {
  const actual = await importOriginal<typeof import('./api')>();
  return {
    ...actual,
    conversations: vi.fn(),
    updateOrganization: vi.fn()
  };
});

import * as api from './api';
import { app } from './app-state.svelte';
import type { Conversation } from './api';

function conversation(overrides: Partial<Conversation> = {}): Conversation {
  return {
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
  };
}

beforeEach(() => {
  vi.mocked(api.conversations).mockResolvedValue([]);
  vi.mocked(api.updateOrganization).mockResolvedValue(undefined);
  app.conversations = [];
  app.selectedConversationId = '';
  app.conversationDetail = null;
  app.showArchived = false;
  app.sidebarSections = { pinned: true, projects: true, recents: true };
  app.sidebarWidth = 274;
  localStorage.clear();
});

afterEach(() => {
  vi.restoreAllMocks();
  app.conversations = [];
  app.sidebarSections = { pinned: true, projects: true, recents: true };
  localStorage.clear();
});

describe('recent conversation lists', () => {
  it('splits pinned chats out of recents and keeps archived chats out of both', () => {
    app.conversations = [
      conversation({ id: 'pinned', pinned: true, updated_at_ms: 30 }),
      conversation({ id: 'recent', updated_at_ms: 20 }),
      conversation({ id: 'archived', archived: true, updated_at_ms: 10 })
    ];
    expect(app.pinnedConversations.map(item => item.id)).toEqual(['pinned']);
    expect(app.recentConversations.map(item => item.id)).toEqual(['recent']);
  });

  it('keeps project chats out of the unfiled recents list', () => {
    app.conversations = [
      conversation({ id: 'a1', folder_id: 'a', updated_at_ms: 30 }),
      conversation({ id: 'b1', folder_id: 'b', updated_at_ms: 20 }),
      conversation({ id: 'plain', updated_at_ms: 10 })
    ];
    expect(app.recentConversations.map(item => item.id)).toEqual(['plain']);
  });

  it('orders one project\'s chats by recency for the inline expansion', () => {
    app.conversations = [
      conversation({ id: 'old', folder_id: 'a', updated_at_ms: 10 }),
      conversation({ id: 'new', folder_id: 'a', updated_at_ms: 30 }),
      conversation({ id: 'other', folder_id: 'b', updated_at_ms: 20 }),
      conversation({ id: 'archived', folder_id: 'a', archived: true, updated_at_ms: 40 })
    ];
    expect(app.projectChats('a').map(item => item.id)).toEqual(['new', 'old']);
  });
});

describe('setPinnedFor', () => {
  it('pins a row optimistically and reloads the list without navigating', async () => {
    const row = conversation({ id: 'c1' });
    app.conversations = [row];
    const pinned = conversation({ id: 'c1', pinned: true });
    vi.mocked(api.conversations).mockResolvedValue([pinned]);

    await app.setPinnedFor('c1', true);

    expect(vi.mocked(api.updateOrganization)).toHaveBeenCalledWith('c1', { pinned: true });
    expect(vi.mocked(api.conversations)).toHaveBeenCalledTimes(1);
    expect(app.conversations).toEqual([pinned]);
    expect(app.selectedConversationId).toBe('');
    expect(app.conversationDetail).toBeNull();
  });

  it('unpins a row and syncs the open conversation when it matches', async () => {
    const row = conversation({ id: 'c1', pinned: true });
    app.conversations = [row];
    app.selectedConversationId = 'c1';
    app.conversationDetail = {
      conversation: {
        ...row,
        instructions: null,
        memory_enabled: true,
        model_plugins: true,
        model_ui: true,
        model_web_search: true
      },
      messages: [],
      branches: []
    };
    vi.mocked(api.conversations).mockResolvedValue([conversation({ id: 'c1' })]);

    await app.setPinnedFor('c1', false);

    expect(vi.mocked(api.updateOrganization)).toHaveBeenCalledWith('c1', { pinned: false });
    expect(app.conversationDetail?.conversation.pinned).toBe(false);
    expect(app.selectedConversationId).toBe('c1');
  });

  it('rolls the optimistic pin back when the request fails', async () => {
    app.conversations = [conversation({ id: 'c1' })];
    vi.mocked(api.updateOrganization).mockRejectedValue(new api.ApiRequestError(500, 'internal', 'Organization update failed.'));

    await app.setPinnedFor('c1', true);

    expect(app.conversations[0].pinned).toBe(false);
    expect(app.selectedConversationId).toBe('');
  });

  it('is a no-op for a row that no longer exists', async () => {
    app.conversations = [];
    await app.setPinnedFor('gone', true);
    expect(vi.mocked(api.updateOrganization)).toHaveBeenCalledWith('gone', { pinned: true });
    expect(app.conversations).toEqual([]);
  });
});

describe('sidebar preferences in app state', () => {
  it('clamps and persists the width on commit', () => {
    app.setSidebarWidth(999, true);
    expect(app.sidebarWidth).toBe(420);
    expect(localStorage.getItem('eggui.sidebarWidth')).toBe('420');
    expect(document.documentElement.style.getPropertyValue('--sidebar-width')).toBe('420px');
    app.setSidebarWidth(120, true);
    expect(app.sidebarWidth).toBe(240);
  });

  it('does not persist an in-flight drag width until it is committed', () => {
    app.setSidebarWidth(330);
    expect(app.sidebarWidth).toBe(330);
    expect(localStorage.getItem('eggui.sidebarWidth')).toBeNull();
    app.setSidebarWidth(app.sidebarWidth, true);
    expect(localStorage.getItem('eggui.sidebarWidth')).toBe('330');
  });

  it('toggles and persists section state, and reopens a collapsed section', () => {
    app.toggleSidebarSection('projects');
    expect(app.sidebarSections.projects).toBe(false);
    expect(JSON.parse(localStorage.getItem('eggui.sidebarSections') as string)).toEqual({
      pinned: true,
      projects: false,
      recents: true
    });
    app.openSidebarSection('projects');
    expect(app.sidebarSections.projects).toBe(true);
    app.openSidebarSection('projects');
    expect(app.sidebarSections.projects).toBe(true);
  });
});
