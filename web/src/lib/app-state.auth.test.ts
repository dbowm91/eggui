import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('./auth-client', () => ({
  login: vi.fn(),
  fetchSession: vi.fn(),
  logout: vi.fn(),
  changePassword: vi.fn()
}));

vi.mock('./api', async importOriginal => {
  const actual = await importOriginal<typeof import('./api')>();
  return {
    ...actual,
    health: vi.fn(),
    connections: vi.fn(),
    conversations: vi.fn(),
    folders: vi.fn(),
    plugins: vi.fn(),
    bots: vi.fn(),
    notifications: vi.fn(),
    unreadNotificationCount: vi.fn(),
    eggsearchStatus: vi.fn(),
    appSettings: vi.fn(),
    subscribeToWorkspaceEvents: vi.fn()
  };
});

import * as auth from './auth-client';
import * as api from './api';
import { app } from './app-state.svelte';
import { router } from './router.svelte';
import { scheduledState } from './scheduled-state.svelte';
import { botsState } from './bots-state.svelte';
import type { AuthSession } from './client-api.generated';

function session(mustChangePassword = false): AuthSession {
  return {
    account: {
      display_name: 'Owner',
      id: 'account-1',
      must_change_password: mustChangePassword,
      permissions: [],
      role: 'owner',
      username: 'owner'
    },
    expires_at_ms: Date.now() + 3_600_000
  };
}

beforeEach(() => {
  vi.mocked(auth.login).mockReset();
  vi.mocked(auth.fetchSession).mockReset();
  vi.mocked(auth.logout).mockReset().mockResolvedValue(true);
  vi.mocked(auth.changePassword).mockReset();
  vi.mocked(api.health).mockReset().mockResolvedValue({ ok: true } as never);
  vi.mocked(api.connections).mockReset().mockResolvedValue([]);
  vi.mocked(api.conversations).mockReset().mockResolvedValue([]);
  vi.mocked(api.folders).mockReset().mockResolvedValue([]);
  vi.mocked(api.plugins).mockReset().mockResolvedValue([]);
  vi.mocked(api.bots).mockReset().mockResolvedValue([]);
  vi.mocked(api.notifications).mockReset().mockResolvedValue([]);
  vi.mocked(api.unreadNotificationCount).mockReset().mockResolvedValue(0);
  vi.mocked(api.eggsearchStatus).mockReset().mockResolvedValue({} as never);
  vi.mocked(api.appSettings).mockReset().mockResolvedValue({} as never);
  vi.mocked(api.subscribeToWorkspaceEvents).mockReset().mockImplementation(() => () => {});
  app.session = null;
  app.authResolved = false;
  app.authBusy = false;
  app.authError = null;
  app.online = false;
  app.conversations = [];
  app.selectedConversationId = '';
  app.conversationDetail = null;
  app.effectiveContext = null;
  scheduledState.reset();
  botsState.reset();
});

afterEach(async () => {
  vi.useRealTimers();
  await app.signOut();
});

describe('sign-in and password-change routing', () => {
  it('navigates to chat after signing in from the login hash', async () => {
    router.navigate('/login');
    vi.mocked(auth.login).mockResolvedValue(session(false));

    await expect(app.signIn('owner', 'password')).resolves.toBe(true);

    expect(router.route).toEqual({ name: 'chat', conversationId: null });
    expect(window.location.hash).toBe('#/chat');
    expect(api.conversations).toHaveBeenCalledTimes(1);
  });

  it('navigates to chat after a forced password change', async () => {
    router.navigate('/login');
    vi.mocked(auth.login).mockResolvedValue(session(true));
    await app.signIn('owner', 'old-password');
    expect(window.location.hash).toBe('#/login');

    vi.mocked(auth.changePassword).mockResolvedValue(session(false));
    await expect(app.changePassword('old-password', 'new-password')).resolves.toBe(true);

    expect(router.route).toEqual({ name: 'chat', conversationId: null });
    expect(window.location.hash).toBe('#/chat');
    expect(api.conversations).toHaveBeenCalledTimes(1);
  });
});

describe('sign-out teardown', () => {
  it('stops polling, resets workspace singletons, and reloads on the next sign-in', async () => {
    vi.useFakeTimers();
    vi.mocked(auth.login).mockResolvedValue(session(false));
    await app.signIn('owner', 'password');
    const internal = app as unknown as {
      bootLoaded: boolean;
      generationPollTimer: ReturnType<typeof setInterval> | undefined;
      workspaceSubscription: (() => void) | null;
    };
    expect(internal.bootLoaded).toBe(true);
    expect(internal.generationPollTimer).toBeDefined();
    expect(internal.workspaceSubscription).not.toBeNull();

    app.conversations = [{ id: 'c1', generating: true } as never];
    const beforePoll = vi.mocked(api.conversations).mock.calls.length;
    await vi.advanceTimersByTimeAsync(3_100);
    expect(vi.mocked(api.conversations).mock.calls.length).toBe(beforePoll + 1);

    scheduledState.tasks = [{ id: 'task-1' } as never];
    botsState.bots = [{ id: 'bot-1' } as never];
    await app.signOut();

    expect(app.session).toBeNull();
    expect(router.route).toEqual({ name: 'login' });
    expect(window.location.hash).toBe('#/login');
    expect(internal.bootLoaded).toBe(false);
    expect(internal.generationPollTimer).toBeUndefined();
    expect(internal.workspaceSubscription).toBeNull();
    expect(scheduledState.tasks).toEqual([]);
    expect(botsState.bots).toEqual([]);

    const afterSignOut = vi.mocked(api.conversations).mock.calls.length;
    await vi.advanceTimersByTimeAsync(6_100);
    expect(vi.mocked(api.conversations).mock.calls.length).toBe(afterSignOut);

    await app.signIn('owner', 'password');
    expect(vi.mocked(api.conversations).mock.calls.length).toBe(afterSignOut + 1);
    expect(vi.mocked(api.subscribeToWorkspaceEvents)).toHaveBeenCalledTimes(2);
    expect(internal.bootLoaded).toBe(true);
    expect(internal.generationPollTimer).toBeDefined();
  });
});
