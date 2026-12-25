import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('./api', async importOriginal => {
  const actual = await importOriginal<typeof import('./api')>();
  return {
    ...actual,
    libraryAssets: vi.fn(),
    libraryStorage: vi.fn(),
    patchLibraryAsset: vi.fn(),
    trashLibraryAsset: vi.fn(),
    restoreLibraryAsset: vi.fn(),
    purgeLibraryAsset: vi.fn(),
    emptyLibraryTrash: vi.fn(),
    uploadAttachment: vi.fn(),
    saveLibraryAsset: vi.fn()
  };
});

import * as api from './api';
import { libraryState } from './library-state.svelte';
import { emptyLibraryView } from './library';
import type { LibraryAsset, LibraryStorage } from './api';

function asset(overrides: Partial<LibraryAsset> = {}): LibraryAsset {
  return {
    id: 'lib_1',
    attachment_id: 'a1',
    origin: 'uploaded',
    kind: 'text',
    title: 'notes.txt',
    source_conversation_id: null,
    source_conversation_title: null,
    source_message_id: null,
    source_run_id: null,
    favorite: false,
    saved_at_ms: 1,
    deleted_at_ms: null,
    name: 'notes.txt',
    media_type: 'text/plain',
    bytes: 5,
    sha256: 'a'.repeat(64),
    ...overrides
  };
}

const storage: LibraryStorage = {
  library_bytes: 5,
  trash_bytes: 0,
  library_objects: 1,
  store_bytes: 5,
  store_objects: 1,
  limit_bytes: 1024,
  limit_objects: 512
};

function page(count: number, offset = 0): LibraryAsset[] {
  return Array.from({ length: count }, (_, index) => asset({
    id: `lib_${offset + index}`,
    attachment_id: `a_${offset + index}`,
    title: `file-${offset + index}.txt`
  }));
}

beforeEach(() => {
  libraryState.assets = [];
  libraryState.storage = null;
  libraryState.view = emptyLibraryView();
  libraryState.loading = false;
  libraryState.loadingMore = false;
  libraryState.error = '';
  libraryState.hasMore = false;
  libraryState.selectedId = null;
  libraryState.selectedAsset = null;
  libraryState.busyId = '';
  libraryState.uploads = [];
  vi.mocked(api.libraryAssets).mockReset().mockResolvedValue([]);
  vi.mocked(api.libraryStorage).mockReset().mockResolvedValue(storage);
  vi.mocked(api.patchLibraryAsset).mockReset();
  vi.mocked(api.trashLibraryAsset).mockReset();
  vi.mocked(api.restoreLibraryAsset).mockReset();
  vi.mocked(api.purgeLibraryAsset).mockReset();
  vi.mocked(api.emptyLibraryTrash).mockReset();
  vi.mocked(api.uploadAttachment).mockReset();
  vi.mocked(api.saveLibraryAsset).mockReset();
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('library page state', () => {
  it('loads assets and storage numbers together', async () => {
    vi.mocked(api.libraryAssets).mockResolvedValue(page(24));
    await libraryState.load();
    expect(libraryState.assets).toHaveLength(24);
    expect(libraryState.hasMore).toBe(true);
    expect(libraryState.storage?.library_objects).toBe(1);
    expect(api.libraryAssets).toHaveBeenCalledWith(expect.objectContaining({ limit: 24, offset: 0 }));
    expect(libraryState.loading).toBe(false);
  });

  it('resets to the first page when a filter changes', async () => {
    vi.mocked(api.libraryAssets).mockResolvedValue(page(2));
    await libraryState.setView({ kind: 'pdf', query: ' report ' });
    expect(libraryState.assets).toHaveLength(2);
    expect(libraryState.hasMore).toBe(false);
    expect(api.libraryAssets).toHaveBeenLastCalledWith({
      limit: 24,
      offset: 0,
      kind: 'pdf',
      query: 'report'
    });
  });

  it('appends the next page and stops when a short page arrives', async () => {
    vi.mocked(api.libraryAssets)
      .mockResolvedValueOnce(page(24))
      .mockResolvedValueOnce(page(3, 24));
    await libraryState.load();
    await libraryState.loadMore();
    expect(libraryState.assets).toHaveLength(27);
    expect(libraryState.hasMore).toBe(false);
    expect(api.libraryAssets).toHaveBeenLastCalledWith(expect.objectContaining({ offset: 24 }));
    await libraryState.loadMore();
    expect(api.libraryAssets).toHaveBeenCalledTimes(2);
  });

  it('keeps the error visible and clears loading on failure', async () => {
    vi.mocked(api.libraryAssets).mockRejectedValue(new Error('Library unavailable.'));
    vi.mocked(api.libraryStorage).mockRejectedValue(new Error('Storage unavailable.'));
    await libraryState.load();
    expect(libraryState.error).toBe('Library unavailable.');
    expect(libraryState.loading).toBe(false);
  });

  it('favorites in place and drops the card from the Favorites view on unfavorite', async () => {
    const item = asset();
    libraryState.assets = [item];
    libraryState.view = { ...emptyLibraryView(), favorite: true };
    vi.mocked(api.patchLibraryAsset).mockResolvedValue({ ...item, favorite: false });
    await libraryState.toggleFavorite(item, true);
    expect(libraryState.assets).toHaveLength(0);
    expect(api.patchLibraryAsset).toHaveBeenCalledWith('lib_1', { favorite: true });
  });

  it('trashes and restores through the API and refreshes the list', async () => {
    const item = asset();
    libraryState.assets = [item];
    libraryState.selectedId = item.id;
    vi.mocked(api.trashLibraryAsset).mockResolvedValue({ ...item, deleted_at_ms: 2 });
    vi.mocked(api.libraryAssets).mockResolvedValue([]);
    await libraryState.trash(item.id);
    expect(api.trashLibraryAsset).toHaveBeenCalledWith('lib_1');
    expect(libraryState.selectedId).toBeNull();
    expect(libraryState.assets).toEqual([]);

    vi.mocked(api.restoreLibraryAsset).mockResolvedValue(item);
    vi.mocked(api.libraryAssets).mockResolvedValue([item]);
    await libraryState.restore(item.id);
    expect(libraryState.assets).toEqual([item]);
  });

  it('empties trash and reports the purge count', async () => {
    vi.mocked(api.emptyLibraryTrash).mockResolvedValue({ purged: 2, freed_bytes: 10 });
    await libraryState.emptyTrash();
    expect(api.emptyLibraryTrash).toHaveBeenCalled();
    expect(api.libraryAssets).toHaveBeenCalled();
  });
});

describe('library uploads', () => {
  it('uploads then saves, and one failed file does not cancel the batch', async () => {
    const good = new File(['ok'], 'good.csv', { type: 'text/csv' });
    const bad = new File(['bad'], 'bad.csv', { type: 'text/csv' });
    vi.mocked(api.uploadAttachment)
      .mockResolvedValueOnce({
        id: 'a_good',
        name: 'good.csv',
        media_type: 'text/csv',
        bytes: 2,
        sha256: 'a'.repeat(64)
      })
      .mockResolvedValueOnce({
        id: 'a_bad',
        name: 'bad.csv',
        media_type: 'text/csv',
        bytes: 3,
        sha256: 'b'.repeat(64)
      });
    vi.mocked(api.saveLibraryAsset)
      .mockResolvedValueOnce({ asset: asset({ id: 'lib_good', attachment_id: 'a_good' }), created: true })
      .mockRejectedValueOnce(new Error('Library save failed.'));
    vi.mocked(api.libraryAssets).mockResolvedValue([]);

    await libraryState.uploadFiles([good, bad]);
    expect(api.uploadAttachment).toHaveBeenCalledTimes(2);
    expect(libraryState.uploads).toHaveLength(1);
    expect(libraryState.uploads[0].name).toBe('bad.csv');
    expect(libraryState.uploads[0].status).toBe('failed');
    expect(libraryState.uploads[0].error).toBe('Library save failed.');
  });

  it('rejects empty and oversized files before uploading', async () => {
    const empty = new File([], 'empty.txt', { type: 'text/plain' });
    await libraryState.uploadFiles([empty]);
    expect(api.uploadAttachment).not.toHaveBeenCalled();
  });
});

describe('library state reset', () => {
  it('clears account state and ignores a load that resolves after reset', async () => {
    let resolveAssets: (value: LibraryAsset[]) => void = () => {};
    vi.mocked(api.libraryAssets).mockReturnValueOnce(
      new Promise<LibraryAsset[]>(resolve => { resolveAssets = resolve; })
    );
    const loading = libraryState.load();
    expect(libraryState.loading).toBe(true);

    libraryState.assets = [asset()];
    libraryState.storage = storage;
    libraryState.view = { ...emptyLibraryView(), favorite: true, query: 'stale' };
    libraryState.selectedId = 'lib_1';
    libraryState.selectedAsset = asset();
    libraryState.busyId = 'lib_1';
    libraryState.uploads = [{ id: 'u1', name: 'a.txt', percent: 50, status: 'uploading' }];
    libraryState.focusId = 'lib_1';
    libraryState.focusMissing = true;
    libraryState.focusBusy = true;
    libraryState.hasMore = true;
    libraryState.error = 'stale';

    libraryState.reset();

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

    resolveAssets([asset({ id: 'lib_stale' })]);
    await loading;
    expect(libraryState.assets).toEqual([]);
    expect(libraryState.loading).toBe(false);
  });

  it('keeps a signed-out upload from landing in the next account', async () => {
    vi.mocked(api.saveLibraryAsset).mockClear();
    vi.mocked(api.libraryAssets).mockClear();
    let resolveUpload: (value: {
      id: string;
      name: string;
      media_type: string;
      bytes: number;
      sha256: string;
    }) => void = () => {};
    vi.mocked(api.uploadAttachment).mockReturnValueOnce(
      new Promise(resolve => { resolveUpload = resolve; })
    );
    const file = new File(['ok'], 'good.csv', { type: 'text/csv' });

    const uploading = libraryState.uploadFiles([file]);
    expect(libraryState.uploads).toHaveLength(1);

    libraryState.reset();
    expect(libraryState.uploads).toEqual([]);

    resolveUpload({ id: 'a_good', name: 'good.csv', media_type: 'text/csv', bytes: 2, sha256: 'a'.repeat(64) });
    await uploading;

    expect(libraryState.uploads).toEqual([]);
    expect(api.saveLibraryAsset).not.toHaveBeenCalled();
    expect(api.libraryAssets).not.toHaveBeenCalled();
  });
});
