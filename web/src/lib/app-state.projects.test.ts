import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('./api', async importOriginal => {
  const actual = await importOriginal<typeof import('./api')>();
  return {
    ...actual,
    conversations: vi.fn(),
    conversation: vi.fn(),
    conversationWidgetSnapshots: vi.fn(),
    conversationEvidence: vi.fn(),
    latestRun: vi.fn(),
    getDraft: vi.fn(),
    folders: vi.fn(),
    updateFolder: vi.fn(),
    deleteFolder: vi.fn(),
    createConversation: vi.fn()
  };
});

vi.mock('./confirm.svelte', () => ({
  confirmDialog: { ask: vi.fn(async () => true) }
}));

import * as api from './api';
import { app } from './app-state.svelte';
import { confirmDialog } from './confirm.svelte';
import type { Conversation, ConversationDetail, Folder } from './api';

function folder(overrides: Partial<Folder> = {}): Folder {
  return {
    id: 'f1',
    name: 'Alpha',
    created_at_ms: 1,
    memory_mode: 'project_only',
    pinned: false,
    icon: 'folder',
    color: 'slate',
    instructions: null,
    ...overrides
  };
}

function conversation(overrides: Partial<Conversation> = {}): Conversation {
  return {
    id: 'c1',
    title: 'Chat',
    created_at_ms: 1,
    updated_at_ms: 1,
    selected_branch_id: 'b1',
    archived: false,
    pinned: false,
    folder_id: 'f1',
    folder_name: 'Alpha',
    ...overrides
  };
}

const emptyDetail = (item: Conversation): ConversationDetail => ({ conversation: item, messages: [], branches: [] });

beforeEach(() => {
  vi.mocked(api.conversations).mockResolvedValue([]);
  vi.mocked(api.folders).mockResolvedValue([]);
  vi.mocked(api.conversation).mockImplementation(async id => emptyDetail(conversation({ id })));
  vi.mocked(api.conversationWidgetSnapshots).mockResolvedValue([]);
  vi.mocked(api.conversationEvidence).mockResolvedValue([]);
  vi.mocked(api.latestRun).mockResolvedValue(null);
  vi.mocked(api.getDraft).mockResolvedValue(null);
  vi.mocked(api.deleteFolder).mockResolvedValue();
  vi.mocked(api.updateFolder).mockImplementation(async (id, patch) => folder({ id, ...patch } as Partial<Folder>));
  vi.mocked(confirmDialog.ask).mockResolvedValue(true);
  app.folders = [];
  app.conversations = [];
  app.selectedFolderId = null;
  app.selectedConversationId = '';
  app.conversationDetail = null;
  app.projectRenameId = '';
  app.projectRenameDraft = '';
});

afterEach(() => {
  vi.restoreAllMocks();
  app.folders = [];
  app.conversations = [];
  app.projectRenameId = '';
});

describe('project getters', () => {
  it('splits pinned and unpinned projects by name', () => {
    app.folders = [
      folder({ id: 'b', name: 'beta', pinned: true }),
      folder({ id: 'a', name: 'Alpha', pinned: true }),
      folder({ id: 'c', name: 'charlie' }),
      folder({ id: 'd', name: 'Delta' })
    ];
    expect(app.pinnedProjects.map(item => item.name)).toEqual(['Alpha', 'beta']);
    expect(app.unpinnedProjects.map(item => item.name)).toEqual(['charlie', 'Delta']);
  });
});

describe('saveProject', () => {
  it('applies the server response and refreshes chats when the name changes', async () => {
    app.folders = [folder()];
    const updated = folder({ name: 'Renamed', icon: 'rocket', color: 'violet', instructions: 'Be brief.' });
    vi.mocked(api.updateFolder).mockResolvedValue(updated);

    const result = await app.saveProject('f1', { name: 'Renamed', icon: 'rocket', color: 'violet', instructions: 'Be brief.' });

    expect(result).toBe(updated);
    expect(vi.mocked(api.updateFolder)).toHaveBeenCalledWith('f1', { name: 'Renamed', icon: 'rocket', color: 'violet', instructions: 'Be brief.' });
    expect(app.folders[0].name).toBe('Renamed');
    expect(vi.mocked(api.conversations)).toHaveBeenCalledTimes(1);
  });

  it('does not refresh chats for an icon-only patch', async () => {
    app.folders = [folder()];
    vi.mocked(api.updateFolder).mockResolvedValue(folder({ icon: 'rocket' }));
    await app.saveProject('f1', { icon: 'rocket' });
    expect(vi.mocked(api.conversations)).not.toHaveBeenCalled();
  });

  it('throws and leaves the folder untouched when the server rejects the patch', async () => {
    app.folders = [folder()];
    vi.mocked(api.updateFolder).mockRejectedValue(new api.ApiRequestError(400, 'duplicate_project_name', 'Another project already uses that name.'));
    await expect(app.saveProject('f1', { name: 'Taken' })).rejects.toThrow('Another project already uses that name.');
    expect(app.folders[0].name).toBe('Alpha');
  });

  it('refuses to save a project that disappeared', async () => {
    await expect(app.saveProject('gone', { name: 'x' })).rejects.toThrow('no longer exists');
    expect(vi.mocked(api.updateFolder)).not.toHaveBeenCalled();
  });
});

describe('setProjectPinned', () => {
  it('pins optimistically and keeps the server response', async () => {
    app.folders = [folder()];
    vi.mocked(api.updateFolder).mockResolvedValue(folder({ pinned: true }));
    await app.setProjectPinned('f1', true);
    expect(vi.mocked(api.updateFolder)).toHaveBeenCalledWith('f1', { pinned: true });
    expect(app.folders[0].pinned).toBe(true);
    expect(app.pinnedProjects).toHaveLength(1);
  });

  it('rolls back when pinning fails', async () => {
    app.folders = [folder()];
    vi.mocked(api.updateFolder).mockRejectedValue(new api.ApiRequestError(404, 'folder_not_found', 'That project no longer exists.'));
    await app.setProjectPinned('f1', true);
    expect(app.folders[0].pinned).toBe(false);
    expect(app.pinnedProjects).toHaveLength(0);
  });
});

describe('deleteProject', () => {
  it('does nothing when the confirmation is declined', async () => {
    app.folders = [folder()];
    vi.mocked(confirmDialog.ask).mockResolvedValue(false);
    await app.deleteProject('f1');
    expect(vi.mocked(api.deleteFolder)).not.toHaveBeenCalled();
    expect(app.folders).toHaveLength(1);
  });

  it('removes the project, clears its filter, and reloads the lists', async () => {
    app.folders = [folder()];
    app.selectedFolderId = 'f1';
    await app.deleteProject('f1');
    expect(vi.mocked(api.deleteFolder)).toHaveBeenCalledWith('f1');
    expect(app.folders).toEqual([]);
    expect(app.selectedFolderId).toBeNull();
    expect(vi.mocked(api.conversations)).toHaveBeenCalled();
  });

  it('keeps the project when the delete request fails', async () => {
    app.folders = [folder()];
    vi.mocked(api.deleteFolder).mockRejectedValue(new api.ApiRequestError(500, 'internal', 'Delete failed.'));
    await app.deleteProject('f1');
    expect(app.folders).toHaveLength(1);
  });
});

describe('newConversationInFolder', () => {
  it('creates the chat in the project and selects it', async () => {
    const created = conversation({ id: 'c9' });
    vi.mocked(api.createConversation).mockResolvedValue(created);
    vi.mocked(api.conversations).mockResolvedValue([created]);
    await app.newConversationInFolder('f1');
    expect(vi.mocked(api.createConversation)).toHaveBeenCalledWith('f1');
    expect(app.selectedConversationId).toBe('c9');
  });
});

describe('project rename', () => {
  it('starts and cancels inline editing', () => {
    app.folders = [folder()];
    app.beginProjectRename('f1');
    expect(app.projectRenameId).toBe('f1');
    expect(app.projectRenameDraft).toBe('Alpha');
    app.cancelProjectRename();
    expect(app.projectRenameId).toBe('');
    expect(app.projectRenameDraft).toBe('');
  });

  it('saves a trimmed name and clears the editor', async () => {
    app.folders = [folder()];
    vi.mocked(api.updateFolder).mockResolvedValue(folder({ name: 'Renamed' }));
    app.beginProjectRename('f1');
    app.projectRenameDraft = '  Renamed  ';
    await app.saveProjectRename();
    expect(vi.mocked(api.updateFolder)).toHaveBeenCalledWith('f1', { name: 'Renamed' });
    expect(app.folders[0].name).toBe('Renamed');
    expect(app.projectRenameId).toBe('');
  });

  it('cancels without a request when the name is blank or unchanged', async () => {
    app.folders = [folder()];
    app.beginProjectRename('f1');
    app.projectRenameDraft = '   ';
    await app.saveProjectRename();
    expect(vi.mocked(api.updateFolder)).not.toHaveBeenCalled();
    app.beginProjectRename('f1');
    await app.saveProjectRename();
    expect(vi.mocked(api.updateFolder)).not.toHaveBeenCalled();
  });

  it('keeps editing and reports when the rename fails', async () => {
    app.folders = [folder()];
    vi.mocked(api.updateFolder).mockRejectedValue(new api.ApiRequestError(400, 'duplicate_project_name', 'Another project already uses that name.'));
    app.beginProjectRename('f1');
    app.projectRenameDraft = 'Taken';
    await app.saveProjectRename();
    expect(app.projectRenameId).toBe('f1');
    expect(app.folders[0].name).toBe('Alpha');
  });
});
