import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { render, screen, waitFor } from '@testing-library/svelte';
import LibraryPage from './components/library/LibraryPage.svelte';

vi.mock('./api', async importOriginal => {
  const actual = await importOriginal<typeof import('./api')>();
  return {
    ...actual,
    libraryAsset: vi.fn(),
    libraryAssets: vi.fn(),
    libraryStorage: vi.fn()
  };
});

import * as api from './api';
import { ApiRequestError, type LibraryAsset, type LibraryStorage } from './api';
import { libraryState } from './library-state.svelte';
import { LIBRARY_PAGE_SIZE, emptyLibraryView } from './library';

function asset(overrides: Partial<LibraryAsset> = {}): LibraryAsset {
  return {
    id: 'lib_1',
    attachment_id: 'a1',
    origin: 'generated',
    kind: 'text',
    title: 'Pizza Flappy Bird',
    source_conversation_id: null,
    source_conversation_title: null,
    source_message_id: null,
    source_run_id: null,
    favorite: false,
    saved_at_ms: 1,
    deleted_at_ms: null,
    name: 'index.html',
    media_type: 'text/html',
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

function pageOf(ids: string[], offset = 0): LibraryAsset[] {
  return ids.map((id, index) => asset({ id, attachment_id: `a_${offset + index}` }));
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
  libraryState.focusId = null;
  libraryState.focusMissing = false;
  libraryState.focusBusy = false;
  vi.mocked(api.libraryAsset).mockReset();
  vi.mocked(api.libraryAssets).mockReset().mockResolvedValue([]);
  vi.mocked(api.libraryStorage).mockReset().mockResolvedValue(storage);
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('Library asset focus', () => {
  it('uses its explicit assetId prop as the focus input', async () => {
    vi.mocked(api.libraryAsset).mockResolvedValue(asset());
    vi.mocked(api.libraryAssets).mockResolvedValue([asset()]);

    render(LibraryPage, { props: { assetId: 'lib_1' } });

    await waitFor(() => expect(api.libraryAsset).toHaveBeenCalledWith('lib_1'));
    expect(libraryState.focusId).toBe('lib_1');
  });

  it('selects and highlights the requested asset', async () => {
    const target = asset();
    vi.mocked(api.libraryAsset).mockResolvedValue(target);
    vi.mocked(api.libraryAssets).mockResolvedValue([asset({ id: 'lib_0' }), target]);

    await libraryState.focusAsset('lib_1');

    expect(api.libraryAsset).toHaveBeenCalledWith('lib_1');
    expect(libraryState.focusId).toBe('lib_1');
    expect(libraryState.selectedId).toBe('lib_1');
    expect(libraryState.focusMissing).toBe(false);
    expect(libraryState.error).toBe('');
    expect(libraryState.view).toEqual(emptyLibraryView());
    expect(libraryState.assets.some(item => item.id === 'lib_1')).toBe(true);
  });

  it('walks further pages when the focused asset is not on the first one', async () => {
    const target = asset({ id: 'lib_99' });
    vi.mocked(api.libraryAsset).mockResolvedValue(target);
    const first = pageOf(Array.from({ length: LIBRARY_PAGE_SIZE }, (_, index) => `lib_${index}`));
    vi.mocked(api.libraryAssets)
      .mockResolvedValueOnce(first)
      .mockResolvedValueOnce([target]);

    await libraryState.focusAsset('lib_99');

    expect(api.libraryAssets).toHaveBeenCalledTimes(2);
    expect(libraryState.selectedId).toBe('lib_99');
    expect(libraryState.focusId).toBe('lib_99');
  });

  it('shows a trashed asset in the trash view', async () => {
    vi.mocked(api.libraryAsset).mockResolvedValue(asset({ deleted_at_ms: 10 }));
    vi.mocked(api.libraryAssets).mockResolvedValue([asset({ deleted_at_ms: 10 })]);

    await libraryState.focusAsset('lib_1');

    expect(libraryState.view.trashed).toBe(true);
    expect(libraryState.selectedId).toBe('lib_1');
  });

  it('keeps an unknown id neutral instead of surfacing an error', async () => {
    vi.mocked(api.libraryAsset).mockRejectedValue(
      new ApiRequestError(404, 'library_asset_not_found', 'Not found.')
    );

    await expect(libraryState.focusAsset('lib_missing')).resolves.toBeUndefined();

    expect(libraryState.focusMissing).toBe(true);
    expect(libraryState.focusId).toBe('lib_missing');
    expect(libraryState.selectedId).toBeNull();
    expect(libraryState.error).toBe('');
  });

  it('reports a real failure while keeping the page usable', async () => {
    vi.mocked(api.libraryAsset).mockRejectedValue(
      new ApiRequestError(500, 'store_error', 'The Library could not be read.')
    );

    await libraryState.focusAsset('lib_1');

    expect(libraryState.focusMissing).toBe(false);
    expect(libraryState.error).toBe('The Library could not be read.');
  });

  it('clears the highlight when the owner selects another file', async () => {
    vi.mocked(api.libraryAsset).mockResolvedValue(asset());
    vi.mocked(api.libraryAssets).mockResolvedValue([asset(), asset({ id: 'lib_2' })]);
    await libraryState.focusAsset('lib_1');
    expect(libraryState.focusId).toBe('lib_1');

    libraryState.select('lib_2');

    expect(libraryState.selectedId).toBe('lib_2');
    expect(libraryState.focusId).toBeNull();
  });

  it('clears the focus when the query is dropped', async () => {
    vi.mocked(api.libraryAsset).mockResolvedValue(asset());
    vi.mocked(api.libraryAssets).mockResolvedValue([asset()]);
    await libraryState.focusAsset('lib_1');

    libraryState.clearFocus();

    expect(libraryState.focusId).toBeNull();
    expect(libraryState.focusMissing).toBe(false);
    expect(libraryState.selectedId).toBe('lib_1');
  });

  it('keeps the fetched asset selected when it lies beyond the page walk', async () => {
    const target = asset({ id: 'lib_beyond', title: 'Deep Link Target' });
    vi.mocked(api.libraryAsset).mockResolvedValue(target);
    vi.mocked(api.libraryAssets).mockImplementation(async query => {
      const offset = query?.offset ?? 0;
      const prefix = offset === 0 ? 'lib' : 'lib_far';
      return pageOf(
        Array.from({ length: LIBRARY_PAGE_SIZE }, (_, index) => `${prefix}_${offset + index}`),
        offset
      );
    });

    await libraryState.focusAsset('lib_beyond');

    expect(api.libraryAssets).toHaveBeenCalledTimes(9);
    expect(libraryState.assets.some(item => item.id === 'lib_beyond')).toBe(false);
    expect(libraryState.selectedId).toBe('lib_beyond');
    expect(libraryState.selected?.id).toBe('lib_beyond');
    expect(libraryState.focusMissing).toBe(false);
    expect(libraryState.focusId).toBe('lib_beyond');

    // A refresh keeps the pinned row; selecting another file drops it.
    await libraryState.load();
    expect(libraryState.selected?.id).toBe('lib_beyond');
    libraryState.select('lib_beyond');
    expect(libraryState.selected?.id).toBe('lib_beyond');
    libraryState.select('lib_0');
    expect(libraryState.selectedAsset).toBeNull();
    expect(libraryState.selected?.id).toBe('lib_0');
  });
});
