import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { app } from './app-state.svelte';
import { toasts } from './toasts.svelte';
import type { AppSettings } from './api';

function settings(overrides: Partial<AppSettings> = {}): AppSettings {
  return {
    web_search_enabled: true,
    memory_enabled: true,
    memory_auto_capture: true,
    memory_sensitive_auto_capture: false,
    web_search_max_tier: 'thorough',
    web_search_standard_deadline_seconds: 120,
    web_search_thorough_deadline_seconds: 600,
    deep_research_deadline_seconds: 1200,
    web_search_subagent_enabled: true,
    web_search_subagent_model: '',
    web_search_subagent_max_global: 4,
    web_search_subagent_max_per_run: 2,
    coding_workspace_ttl_days: 0,
    coding_max_workspaces: 8,
    coding_max_running_workspaces: 2,
    coding_idle_stop_minutes: 15,
    coding_workspace_cpus: 2,
    coding_workspace_memory_mb: 4096,
    coding_workspace_home_mb: 2048,
    ...overrides
  };
}

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });
}

beforeEach(() => {
  toasts.clear();
  app.spaceRefreshEnabled = false;
  app.scheduledSettingsBusy = '';
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe('space refresh switch', () => {
  it('mirrors the server flag', () => {
    app.applyAppSettings(settings({ space_refresh_enabled: true }));

    expect(app.spaceRefreshEnabled).toBe(true);
  });

  it('defaults to off so no scheduled refresh runs until the owner opts in', () => {
    app.applyAppSettings(settings());

    expect(app.spaceRefreshEnabled).toBe(false);
  });

  it('sends the switch through the settings patch and mirrors the answer', async () => {
    const fetchMock = vi.fn((url: string, init?: RequestInit) => {
      expect(url).toBe('/api/v1/settings');
      expect(init?.method).toBe('PATCH');
      return Promise.resolve(json(settings({ space_refresh_enabled: true })));
    });
    vi.stubGlobal('fetch', fetchMock);

    const ok = await app.updateScheduledSettings(
      { space_refresh_enabled: true },
      'Scheduled page refresh enabled.'
    );

    expect(ok).toBe(true);
    const body = JSON.parse((fetchMock.mock.calls[0][1] as RequestInit).body as string);
    expect(body).toEqual({ space_refresh_enabled: true });
    expect(app.spaceRefreshEnabled).toBe(true);
    expect(app.scheduledSettingsBusy).toBe('');
  });

  it('keeps the switch off when the server refuses the patch', async () => {
    vi.stubGlobal('fetch', vi.fn(() => Promise.resolve(json({ message: 'nope' }, 500))));

    const ok = await app.updateScheduledSettings(
      { space_refresh_enabled: true },
      'Scheduled page refresh enabled.'
    );

    expect(ok).toBe(false);
    expect(app.spaceRefreshEnabled).toBe(false);
    expect(app.scheduledSettingsBusy).toBe('');
  });
});

describe('Space M007 conversation lease', () => {
  function stubSelection(): ReturnType<typeof vi.spyOn> {
    return vi.spyOn(app, 'selectConversation').mockImplementation(async (id: string) => {
      app.selectedConversationId = id;
    });
  }

  beforeEach(() => {
    app.conversationLease = '';
    app.messageDraft = '';
    app.draftOwnerId = '';
    app.selectedConversationId = '';
    app.selectedConnectionId = '';
    app.selectedModelId = '';
  });

  it('holds the selection against the route sync and gives it back on release', async () => {
    const select = stubSelection();
    app.selectedConversationId = 'chat-1';

    await app.leaseConversation('page-chat');
    expect(app.conversationLease).toBe('page-chat');
    // The Space route names no conversation, so the route sync clears the
    // selection. The lease keeps it.
    app.clearConversation();
    expect(app.selectedConversationId).toBe('page-chat');

    await app.releaseConversationLease('chat-1');
    expect(app.conversationLease).toBe('');
    expect(select).toHaveBeenCalledWith('page-chat');
    expect(select).toHaveBeenCalledWith('chat-1');
  });

  it('keeps the chat composer draft out of the leased conversation', async () => {
    stubSelection();
    app.messageDraft = 'the owner is writing';
    app.draftOwnerId = 'chat-1';

    await app.leaseConversation('page-chat');
    expect(app.messageDraft).toBe('the owner is writing');
    expect(app.draftOwnerId).toBe('chat-1');

    await app.releaseConversationLease('chat-1');
    expect(app.messageDraft).toBe('the owner is writing');
    expect(app.draftOwnerId).toBe('chat-1');
  });

  it('releases the lease without touching the selection when the surface leaves', async () => {
    stubSelection();
    await app.leaseConversation('page-chat');

    await app.releaseConversationLease(null);
    expect(app.conversationLease).toBe('');
    expect(app.selectedConversationId).toBe('page-chat');
  });

  it('refuses an empty pane message without touching the chat draft', async () => {
    app.messageDraft = 'the owner is writing';
    expect(await app.sendText('   ')).toBe(false);
    expect(app.messageDraft).toBe('the owner is writing');
  });

  it('asks for a model before a pane send', async () => {
    expect(await app.sendText('hello')).toBe(false);
    expect(app.runError).toContain('model');
  });
});
