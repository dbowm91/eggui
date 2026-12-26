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
import { ownerQueueState } from './owner-queue-state.svelte';
import { agentsState } from './agents-state.svelte';
import { spaceState } from './space-state.svelte';
import { libraryState } from './library-state.svelte';
import { petLibrary } from './pets/pet-library.svelte';
import { emptyLibraryView } from './library';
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
  ownerQueueState.reset();
  agentsState.reset();
  spaceState.reset();
  libraryState.reset();
  petLibrary.reset();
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
    ownerQueueState.roots = [{ id: 'root' } as never];
    ownerQueueState.rows = [{ rootAgentId: 'root', item: { id: 'q1' } } as never];
    ownerQueueState.quarantine = [{ id: 'm1' } as never];
    ownerQueueState.loading = true;
    ownerQueueState.quarantineLoading = true;
    agentsState.tree = [{ id: 'a1' } as never];
    agentsState.detail = { agent: { id: 'a1' } } as never;
    agentsState.currentAgentId = 'a1';
    agentsState.actionPending = true;
    agentsState.loading = true;
    agentsState.error = 'stale';
    spaceState.pages = [{ id: 'p1' } as never];
    spaceState.current = { id: 'p1', title: 'Page', body_md: 'Body', assets: [] } as never;
    spaceState.draftTitle = 'Draft';
    spaceState.draftBody = 'Body';
    spaceState.revisions = [{ page_id: 'p1', revision: 1 } as never];
    spaceState.saving = true;
    spaceState.loadingRevisions = true;
    spaceState.conflict = { currentRevision: 2, currentBodySha256: 'hash' };
    spaceState.checklistNotice = 'Checked.';
    spaceState.error = 'stale';
    spaceState.showArchived = true;
    spaceState.expandedPageIds = ['p1'];
    libraryState.assets = [{ id: 'lib_1' } as never];
    libraryState.storage = { library_bytes: 5 } as never;
    libraryState.view = { ...emptyLibraryView(), favorite: true, query: 'stale' };
    libraryState.loading = true;
    libraryState.loadingMore = true;
    libraryState.error = 'stale';
    libraryState.hasMore = true;
    libraryState.selectedId = 'lib_1';
    libraryState.selectedAsset = { id: 'lib_1' } as never;
    libraryState.busyId = 'lib_1';
    libraryState.uploads = [{ id: 'u1', name: 'a.txt', percent: 10, status: 'uploading' }];
    libraryState.focusId = 'lib_1';
    libraryState.focusMissing = true;
    libraryState.focusBusy = true;
    petLibrary.uploaded = [
      { id: 'pet-1', name: 'Old Pet', description: '', src: '/api/v1/pets/pet-1/spritesheet', origin: 'uploaded' }
    ];
    petLibrary.error = 'stale';
    await app.signOut();

    expect(app.session).toBeNull();
    expect(router.route).toEqual({ name: 'login' });
    expect(window.location.hash).toBe('#/login');
    expect(internal.bootLoaded).toBe(false);
    expect(internal.generationPollTimer).toBeUndefined();
    expect(internal.workspaceSubscription).toBeNull();
    expect(scheduledState.tasks).toEqual([]);
    expect(botsState.bots).toEqual([]);
    expect(ownerQueueState.roots).toEqual([]);
    expect(ownerQueueState.rows).toEqual([]);
    expect(ownerQueueState.quarantine).toEqual([]);
    expect(ownerQueueState.loading).toBe(false);
    expect(ownerQueueState.quarantineLoading).toBe(false);
    expect(agentsState.tree).toEqual([]);
    expect(agentsState.detail).toBeNull();
    expect(agentsState.groupDetails).toEqual([]);
    expect(agentsState.currentAgentId).toBeNull();
    expect(agentsState.actionPending).toBe(false);
    expect(agentsState.loading).toBe(false);
    expect(agentsState.error).toBe('');
    expect(spaceState.pages).toEqual([]);
    expect(spaceState.current).toBeNull();
    expect(spaceState.draftTitle).toBe('');
    expect(spaceState.draftBody).toBe('');
    expect(spaceState.revisions).toEqual([]);
    expect(spaceState.saving).toBe(false);
    expect(spaceState.loadingRevisions).toBe(false);
    expect(spaceState.conflict).toBeNull();
    expect(spaceState.checklistNotice).toBe('');
    expect(spaceState.error).toBe('');
    expect(spaceState.showArchived).toBe(false);
    expect(spaceState.expandedPageIds).toEqual([]);
    expect(libraryState.assets).toEqual([]);
    expect(libraryState.storage).toBeNull();
    expect(libraryState.view).toEqual(emptyLibraryView());
    expect(libraryState.loading).toBe(false);
    expect(libraryState.loadingMore).toBe(false);
    expect(libraryState.error).toBe('');
    expect(libraryState.hasMore).toBe(false);
    expect(libraryState.selectedId).toBeNull();
    expect(libraryState.selectedAsset).toBeNull();
    expect(libraryState.busyId).toBe('');
    expect(libraryState.uploads).toEqual([]);
    expect(libraryState.focusId).toBeNull();
    expect(libraryState.focusMissing).toBe(false);
    expect(libraryState.focusBusy).toBe(false);
    expect(petLibrary.uploaded).toEqual([]);
    expect(petLibrary.error).toBeNull();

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
