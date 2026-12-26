import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';

vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return { ...actual, libraryAssets: vi.fn() };
});

import * as api from '../../api';
import AddFromLibraryDialog from './AddFromLibraryDialog.svelte';
import type { LibraryAsset } from '../../api';

function asset(id: string, title: string): LibraryAsset {
  return {
    id,
    attachment_id: 'att-' + id,
    origin: 'uploaded',
    kind: 'text',
    title,
    source_conversation_id: null,
    source_conversation_title: null,
    source_message_id: null,
    source_run_id: null,
    favorite: false,
    saved_at_ms: 1,
    deleted_at_ms: null,
    name: title,
    media_type: 'text/plain',
    bytes: 5,
    sha256: 'a'.repeat(64)
  };
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => { resolve = res; reject = rej; });
  return { promise, resolve, reject };
}

function props() {
  return { open: true, pendingCount: 0, onClose: vi.fn(), onAttach: vi.fn() };
}

const wait = (ms: number) => new Promise(resolve => setTimeout(resolve, ms));

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe('AddFromLibraryDialog search ownership (C5-W2)', () => {
  it('keeps the newest search response and attaches the displayed assets', async () => {
    vi.mocked(api.libraryAssets).mockResolvedValueOnce([]);
    const options = props();
    render(AddFromLibraryDialog, { props: options });
    await waitFor(() => expect(api.libraryAssets).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(screen.queryByText('Loading saved files…')).toBeNull());

    const alpha = deferred<LibraryAsset[]>();
    const beta = deferred<LibraryAsset[]>();
    vi.mocked(api.libraryAssets).mockReturnValueOnce(alpha.promise).mockReturnValueOnce(beta.promise);
    const input = screen.getByPlaceholderText('Search saved files…');

    await fireEvent.input(input, { target: { value: 'alpha' } });
    await wait(240);
    expect(api.libraryAssets).toHaveBeenCalledTimes(2);
    expect(api.libraryAssets).toHaveBeenLastCalledWith({ query: 'alpha', limit: 30 });

    await fireEvent.input(input, { target: { value: 'beta' } });
    await wait(240);
    expect(api.libraryAssets).toHaveBeenCalledTimes(3);
    expect(api.libraryAssets).toHaveBeenLastCalledWith({ query: 'beta', limit: 30 });

    const betaAsset = asset('lib-beta', 'Beta file');
    const alphaAsset = asset('lib-alpha', 'Alpha file');
    beta.resolve([betaAsset]);
    await waitFor(() => expect(screen.getByText('Beta file')).toBeTruthy());
    alpha.resolve([alphaAsset]);
    await wait(20);
    expect(screen.getByText('Beta file')).toBeTruthy();
    expect(screen.queryByText('Alpha file')).toBeNull();

    await fireEvent.click(screen.getByRole('checkbox'));
    await fireEvent.click(screen.getByRole('button', { name: /Attach 1/ }));
    expect(options.onAttach).toHaveBeenCalledWith([betaAsset]);
  });

  it('drops pending debounce and in-flight loads when closed, and ignores a late response', async () => {
    vi.mocked(api.libraryAssets).mockResolvedValueOnce([]);
    const options = props();
    const view = render(AddFromLibraryDialog, { props: options });
    await waitFor(() => expect(api.libraryAssets).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(screen.queryByText('Loading saved files…')).toBeNull());

    // A debounce pending when the dialog closes must not call the API.
    const input = screen.getByPlaceholderText('Search saved files…');
    await fireEvent.input(input, { target: { value: 'pending' } });
    await view.rerender({ ...options, open: false });
    await wait(240);
    expect(api.libraryAssets).toHaveBeenCalledTimes(1);

    // Reopen starts a fresh load; a stale in-flight load from before close
    // must not paint over it.
    const stale = deferred<LibraryAsset[]>();
    const fresh = deferred<LibraryAsset[]>();
    vi.mocked(api.libraryAssets).mockReturnValueOnce(stale.promise).mockReturnValueOnce(fresh.promise);
    await view.rerender({ ...options, open: true });
    await waitFor(() => expect(api.libraryAssets).toHaveBeenCalledTimes(2));
    await view.rerender({ ...options, open: false });
    await view.rerender({ ...options, open: true });
    await waitFor(() => expect(api.libraryAssets).toHaveBeenCalledTimes(3));

    fresh.resolve([asset('lib-fresh', 'Fresh file')]);
    await waitFor(() => expect(screen.getByText('Fresh file')).toBeTruthy());
    stale.resolve([asset('lib-stale', 'Stale file')]);
    await wait(20);
    expect(screen.getByText('Fresh file')).toBeTruthy();
    expect(screen.queryByText('Stale file')).toBeNull();
  });
});
