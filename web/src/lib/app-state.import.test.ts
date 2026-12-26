import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('./api', async importOriginal => {
  const actual = await importOriginal<typeof import('./api')>();
  return {
    ...actual,
    importBundle: vi.fn(),
    conversations: vi.fn(),
    folders: vi.fn(),
    memories: vi.fn(),
    memoryStatus: vi.fn()
  };
});

import * as api from './api';
import { app } from './app-state.svelte';
import { confirmDialog } from './confirm.svelte';
import { toasts } from './toasts.svelte';
import type { ConversationDetail, ImportPreviewCounts, PortableBundle } from './api';

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => { resolve = res; reject = rej; });
  return { promise, resolve, reject };
}

const bundle = { conversations: [] } as unknown as PortableBundle;
const preview: ImportPreviewCounts = {
  conversations: 1,
  branches: 1,
  messages: 2,
  runs: 1,
  existing_id_conflicts: 0
};

function fakeFile() {
  return {
    name: 'archive.json',
    size: 100,
    text: vi.fn(async () => JSON.stringify(bundle))
  } as unknown as File;
}

function selectEvent(file: File) {
  return { currentTarget: { files: [file] } } as unknown as Event;
}

function submitEvent() {
  return { preventDefault: vi.fn() } as unknown as SubmitEvent;
}

const detail: ConversationDetail = {
  conversation: {
    id: 'c1',
    title: 'Chat c1',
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
};

beforeEach(() => {
  vi.mocked(api.importBundle).mockReset();
  vi.mocked(api.conversations).mockResolvedValue([]);
  vi.mocked(api.folders).mockResolvedValue([]);
  vi.mocked(api.memories).mockResolvedValue([]);
  vi.mocked(api.memoryStatus).mockRejectedValue(new Error('not needed'));
  app.importFile = null;
  app.importBundleDraft = null;
  app.importMode = 'merge';
  app.importPreviewMode = null;
  app.importPreview = '';
  app.importing = false;
  app.selectedConversationId = '';
  app.conversationDetail = null;
  app.conversations = [];
  app.folders = [];
  toasts.clear();
});

afterEach(() => {
  confirmDialog.cancel();
  vi.restoreAllMocks();
  toasts.clear();
  app.importFile = null;
  app.importBundleDraft = null;
  app.importMode = 'merge';
  app.importPreviewMode = null;
  app.importPreview = '';
  app.importing = false;
  app.selectedConversationId = '';
  app.conversationDetail = null;
});

describe('import mode validation and capture (C5-W6)', () => {
  it('validates under the selected mode and invalidates when the mode changes', async () => {
    app.selectImportFile(selectEvent(fakeFile()));
    vi.mocked(api.importBundle).mockResolvedValue({ preview, imported: false });

    await app.preflightImport(submitEvent());
    expect(api.importBundle).toHaveBeenCalledWith(bundle, 'merge', true);
    expect(app.importBundleDraft).not.toBeNull();
    expect(app.importPreviewMode).toBe('merge');
    expect(app.importPreview).toContain('1 conversations');

    app.setImportMode('replace');
    expect(app.importMode).toBe('replace');
    expect(app.importBundleDraft).toBeNull();
    expect(app.importPreview).toBe('');
    expect(app.importPreviewMode).toBeNull();

    await app.preflightImport(submitEvent());
    expect(api.importBundle).toHaveBeenLastCalledWith(bundle, 'replace', true);
    expect(app.importPreviewMode).toBe('replace');
    expect(app.importBundleDraft).not.toBeNull();
  });

  it('ignores preflight results when the owner changed the mode while validating', async () => {
    app.selectImportFile(selectEvent(fakeFile()));
    const pending = deferred<{ preview: ImportPreviewCounts; imported: boolean }>();
    vi.mocked(api.importBundle).mockReturnValue(pending.promise);

    const validating = app.preflightImport(submitEvent());
    await vi.waitFor(() => expect(api.importBundle).toHaveBeenCalledTimes(1));
    app.setImportMode('replace');
    pending.resolve({ preview, imported: false });
    await validating;
    expect(app.importBundleDraft).toBeNull();
    expect(app.importPreview).toBe('');
    expect(app.importPreviewMode).toBeNull();
  });

  it('captures the validated merge mode for apply even if the mode state changes in flight', async () => {
    app.selectedConversationId = 'c1';
    app.conversationDetail = detail;
    app.selectImportFile(selectEvent(fakeFile()));
    vi.mocked(api.importBundle).mockResolvedValueOnce({ preview, imported: false });
    await app.preflightImport(submitEvent());

    const pending = deferred<{ preview: ImportPreviewCounts; imported: boolean }>();
    vi.mocked(api.importBundle).mockReturnValueOnce(pending.promise);
    const ask = vi.spyOn(confirmDialog, 'ask');
    const applying = app.applyImport();
    expect(app.importing).toBe(true);
    expect(ask).not.toHaveBeenCalled();
    app.setImportMode('replace');
    expect(app.importMode).toBe('merge');
    app.importMode = 'replace';

    pending.resolve({ preview, imported: true });
    await applying;
    expect(api.importBundle).toHaveBeenLastCalledWith(bundle, 'merge', false);
    expect(app.selectedConversationId).toBe('c1');
    expect(app.importing).toBe(false);
    expect(app.importBundleDraft).toBeNull();
    expect(app.importPreviewMode).toBeNull();
  });

  it('uses the captured replace mode for confirmation, apply and post-import clearing', async () => {
    app.selectedConversationId = 'c1';
    app.conversationDetail = detail;
    app.setImportMode('replace');
    app.selectImportFile(selectEvent(fakeFile()));
    vi.mocked(api.importBundle).mockResolvedValueOnce({ preview, imported: false });
    await app.preflightImport(submitEvent());

    const ask = vi.spyOn(confirmDialog, 'ask').mockResolvedValue(true);
    vi.mocked(api.importBundle).mockResolvedValueOnce({ preview, imported: true });
    await app.applyImport();
    expect(ask).toHaveBeenCalledTimes(1);
    expect(ask.mock.calls[0][0].title).toBe('Replace local conversations?');
    expect(api.importBundle).toHaveBeenLastCalledWith(bundle, 'replace', false);
    expect(app.selectedConversationId).toBe('');
    expect(app.importing).toBe(false);
    expect(app.importBundleDraft).toBeNull();
    expect(app.importPreviewMode).toBeNull();
  });

  it('keeps a validated draft retryable when apply fails', async () => {
    app.selectedConversationId = 'c1';
    app.conversationDetail = detail;
    app.setImportMode('replace');
    app.selectImportFile(selectEvent(fakeFile()));
    vi.mocked(api.importBundle).mockResolvedValueOnce({ preview, imported: false });
    await app.preflightImport(submitEvent());
    vi.spyOn(confirmDialog, 'ask').mockResolvedValue(true);
    vi.mocked(api.importBundle).mockRejectedValueOnce(new Error('Import failed.'));

    await app.applyImport();
    expect(app.importBundleDraft).not.toBeNull();
    expect(app.importPreviewMode).toBe('replace');
    expect(app.selectedConversationId).toBe('c1');
    expect(app.importing).toBe(false);
  });

  it('does not apply a validated draft if the mode changed without invalidating it', async () => {
    app.selectImportFile(selectEvent(fakeFile()));
    vi.mocked(api.importBundle).mockResolvedValueOnce({ preview, imported: false });
    await app.preflightImport(submitEvent());
    app.importMode = 'replace';
    await app.applyImport();
    expect(vi.mocked(api.importBundle)).toHaveBeenCalledTimes(1);
    expect(app.importBundleDraft).not.toBeNull();
  });
});
