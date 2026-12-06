import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('./api', async importOriginal => {
  const actual = await importOriginal<typeof import('./api')>();
  return {
    ...actual,
    conversations: vi.fn(),
    conversationsInFolder: vi.fn()
  };
});

import * as api from './api';
import { app } from './app-state.svelte';
import type { Conversation } from './api';

function conversation(id: string, updated: number, folder = 'f1'): Conversation {
  return {
    id,
    title: `Chat ${id}`,
    created_at_ms: updated,
    updated_at_ms: updated,
    selected_branch_id: 'b1',
    archived: false,
    pinned: false,
    folder_id: folder,
    folder_name: 'Alpha',
    page_id: null
  };
}

beforeEach(() => {
  vi.mocked(api.conversations).mockReset();
  vi.mocked(api.conversationsInFolder).mockReset();
  vi.mocked(api.conversations).mockResolvedValue([]);
  vi.mocked(api.conversationsInFolder).mockResolvedValue([]);
  app.projectHomeId = '';
  app.projectHomeChats = [];
  app.projectHomeExhausted = false;
  app.projectHomeError = '';
  app.projectHomeLoading = false;
});

afterEach(() => {
  vi.restoreAllMocks();
  app.projectHomeChats = [];
});

describe('project home paging', () => {
  it('loads the first page, then appends the next page', async () => {
    const firstPage = Array.from({ length: 25 }, (_value, index) => conversation(`c${index}`, 100 - index));
    const secondPage = [conversation('c25', 10)];
    vi.mocked(api.conversationsInFolder)
      .mockResolvedValueOnce(firstPage)
      .mockResolvedValueOnce(secondPage);

    await app.openProjectHome('f1');
    expect(vi.mocked(api.conversationsInFolder)).toHaveBeenCalledWith('f1', 25, 0);
    expect(app.projectHomeChats).toHaveLength(25);
    expect(app.projectHomeExhausted).toBe(false);

    await app.loadMoreProjectChats();
    expect(vi.mocked(api.conversationsInFolder)).toHaveBeenLastCalledWith('f1', 25, 25);
    expect(app.projectHomeChats).toHaveLength(26);
    expect(app.projectHomeExhausted).toBe(true);
  });

  it('stops at a short page and never pages past the end', async () => {
    vi.mocked(api.conversationsInFolder).mockResolvedValue([conversation('only', 5)]);
    await app.openProjectHome('f1');
    expect(app.projectHomeExhausted).toBe(true);
    await app.loadMoreProjectChats();
    expect(vi.mocked(api.conversationsInFolder)).toHaveBeenCalledTimes(1);
  });

  it('deduplicates a chat that arrives twice', async () => {
    vi.mocked(api.conversationsInFolder)
      .mockResolvedValueOnce([conversation('dup', 20), conversation('b', 10)])
      .mockResolvedValueOnce([conversation('b', 10)]);
    await app.openProjectHome('f1');
    await app.loadMoreProjectChats();
    expect(app.projectHomeChats.map(item => item.id)).toEqual(['dup', 'b']);
  });

  it('surfaces a load error without dropping the loaded list', async () => {
    const page = Array.from({ length: 25 }, (_value, index) => conversation(`c${index}`, 100 - index));
    vi.mocked(api.conversationsInFolder)
      .mockResolvedValueOnce(page)
      .mockRejectedValueOnce(new api.ApiRequestError(500, 'internal', 'List failed.'));
    await app.openProjectHome('f1');
    await app.loadMoreProjectChats();
    expect(app.projectHomeChats).toHaveLength(25);
    expect(app.projectHomeError).toBe('List failed.');
    expect(app.projectHomeExhausted).toBe(false);
  });

  it('ignores a page that resolves after switching projects', async () => {
    let resolveFirst: (value: Conversation[]) => void = () => {};
    vi.mocked(api.conversationsInFolder)
      .mockImplementationOnce(() => new Promise(resolve => { resolveFirst = resolve; }))
      .mockResolvedValueOnce([conversation('second', 10, 'f2')]);

    const first = app.openProjectHome('f1');
    await app.openProjectHome('f2');
    resolveFirst([conversation('stale', 10, 'f1')]);
    await first;

    expect(app.projectHomeId).toBe('f2');
    expect(app.projectHomeChats.map(item => item.id)).toEqual(['second']);
  });

  it('does not start a load without a project id', async () => {
    app.projectHomeId = '';
    await app.loadMoreProjectChats();
    expect(vi.mocked(api.conversationsInFolder)).not.toHaveBeenCalled();
  });
});
