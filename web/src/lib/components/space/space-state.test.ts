import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, waitFor } from '@testing-library/svelte';

vi.mock('../../space-api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../space-api')>();
  return {
    ...actual,
    archivePage: vi.fn(),
    attachPageAsset: vi.fn(),
    getPage: vi.fn(),
    listPageRevisions: vi.fn(),
    listPages: vi.fn(),
    reorderPage: vi.fn(),
    restorePage: vi.fn(),
    restorePageRevision: vi.fn(),
    updatePage: vi.fn()
  };
});

import * as api from '../../space-api';
import { spaceState, buildPageTree } from '../../space-state.svelte';
import PageEditor from './PageEditor.svelte';
import type { PageDetail, PageSummary } from '../../space-api';

const page: PageDetail = {
  id: 'p1', parent_id: null, title: 'Page one', body_md: 'Original', revision: 1,
  created_at_ms: 1, updated_at_ms: 1, archived_at_ms: null, auto_apply: false, last_refresh_at_ms: null, path: [], assets: []
};

const child: PageSummary = { ...page, id: 'p2', parent_id: 'p1', title: 'Child' };
const grandchild: PageSummary = { ...page, id: 'p3', parent_id: 'p2', title: 'Grandchild' };

beforeEach(() => {
  spaceState.pages = [page, child, grandchild];
  spaceState.current = { ...page };
  spaceState.draftTitle = page.title;
  spaceState.draftBody = page.body_md;
  spaceState.revisions = [];
  spaceState.loading = false;
  spaceState.loadingRevisions = false;
  spaceState.saving = false;
  spaceState.error = '';
  spaceState.conflict = null;
  spaceState.showArchived = false;
  vi.mocked(api.archivePage).mockReset().mockResolvedValue(undefined);
  vi.mocked(api.attachPageAsset).mockReset();
  vi.mocked(api.getPage).mockReset().mockResolvedValue({ ...page });
  vi.mocked(api.listPageRevisions).mockReset().mockResolvedValue([]);
  vi.mocked(api.listPages).mockReset().mockResolvedValue([page, child, grandchild]);
  vi.mocked(api.reorderPage).mockReset().mockResolvedValue([]);
  vi.mocked(api.restorePage).mockReset().mockResolvedValue(undefined);
  vi.mocked(api.restorePageRevision).mockReset();
  vi.mocked(api.updatePage).mockReset().mockResolvedValue({ ...page, revision: 2, body_md: 'My draft' });
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe('Space page state', () => {
  it('preserves the server sibling order instead of sorting by recency', () => {
    const firstRoot: PageSummary = { ...page, id: 'root-first', title: 'First root', updated_at_ms: 1 };
    const secondRoot: PageSummary = { ...page, id: 'root-second', title: 'Second root', updated_at_ms: 20 };
    const parent: PageSummary = { ...page, id: 'parent', title: 'Parent', updated_at_ms: 50 };
    const firstChild: PageSummary = { ...child, id: 'child-first', parent_id: 'parent', title: 'First child', updated_at_ms: 2 };
    const secondChild: PageSummary = { ...child, id: 'child-second', parent_id: 'parent', title: 'Second child', updated_at_ms: 30 };

    const tree = buildPageTree([firstRoot, secondRoot, parent, firstChild, secondChild]);

    expect(tree.map(node => node.page.id)).toEqual(['root-first', 'root-second', 'parent']);
    expect(tree[2].children.map(node => node.page.id)).toEqual(['child-first', 'child-second']);
  });

  it('applies the new sibling order returned by the reorder API', async () => {
    const first: PageSummary = { ...page, id: 'first', title: 'First' };
    const second: PageSummary = { ...page, id: 'second', title: 'Second' };
    spaceState.pages = [first, second];
    vi.mocked(api.reorderPage).mockResolvedValue([second, first]);

    await expect(spaceState.reorderPage('first', 'down')).resolves.toBe(true);

    expect(api.reorderPage).toHaveBeenCalledWith('first', 'down');
    expect(spaceState.pages.map(item => item.id)).toEqual(['second', 'first']);
  });

  it.each([{ ctrlKey: true }, { metaKey: true }])('saves from the editor shortcut', async modifier => {
    spaceState.draftBody = 'My draft';
    const onSave = vi.fn(() => { void spaceState.save(); });
    const { getByRole } = render(PageEditor, { props: {
      page: { ...page }, title: page.title, body: 'My draft', saving: false, dirty: true,
      error: '', conflict: null, onTitleChange: vi.fn(), onBodyChange: vi.fn(), onSave,
      onReload: vi.fn(), onCopyDraft: vi.fn()
    }});

    const event = new KeyboardEvent('keydown', { key: 's', ...modifier, bubbles: true, cancelable: true });
    getByRole('textbox', { name: 'Markdown editor' }).dispatchEvent(event);

    expect(event.defaultPrevented).toBe(true);
    expect(onSave).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(api.updatePage).toHaveBeenCalledWith('p1', {
      title: 'Page one', body_md: 'My draft', expected_revision: 1
    }));
  });

  it('keeps the draft and exposes current revision data after a stale save', async () => {
    const stale = new api.SpaceApiError(409, 'page_revision_conflict', 'Stale revision.', 2, 'body-hash');
    vi.mocked(api.updatePage).mockRejectedValue(stale);
    spaceState.draftBody = 'My draft';

    await expect(spaceState.save()).resolves.toBe(false);

    expect(spaceState.conflict).toEqual({ currentRevision: 2, currentBodySha256: 'body-hash', sourceRunId: null });
    expect(spaceState.draftBody).toBe('My draft');
    expect(spaceState.error).toContain('Your draft is still here');
  });

  it('names the source run in the conflict banner when the API provides it', async () => {
    const stale = new api.SpaceApiError(409, 'page_revision_conflict', 'Stale revision.', 2, 'body-hash', 'run-42');
    vi.mocked(api.updatePage).mockRejectedValue(stale);
    spaceState.draftBody = 'My draft';

    await expect(spaceState.save()).resolves.toBe(false);
    const { getByRole } = render(PageEditor, { props: {
      page: { ...page }, title: spaceState.draftTitle, body: spaceState.draftBody, saving: false, dirty: true,
      error: spaceState.error, conflict: spaceState.conflict, onTitleChange: vi.fn(), onBodyChange: vi.fn(),
      onSave: vi.fn(), onReload: vi.fn(), onCopyDraft: vi.fn()
    } });

    expect(spaceState.conflict?.sourceRunId).toBe('run-42');
    expect(getByRole('alert').textContent).toContain('moved by run run-42');
    expect(spaceState.draftBody).toBe('My draft');
  });

  it('refuses a move into a descendant', async () => {
    await expect(spaceState.move('p1', 'p3')).resolves.toBe(false);
    expect(api.updatePage).not.toHaveBeenCalled();
    expect(spaceState.error).toContain('cannot be moved');
  });

  it('hides an archived subtree from the active tree', async () => {
    spaceState.current = { ...page, id: 'p3', parent_id: 'p2', title: 'Grandchild' };
    vi.mocked(api.listPages).mockResolvedValue([]);

    await expect(spaceState.archive('p1')).resolves.toBe(true);

    expect(api.archivePage).toHaveBeenCalledWith('p1');
    expect(spaceState.pages).toEqual([]);
    expect(spaceState.current).toBeNull();
    expect(buildPageTree(spaceState.pages)).toEqual([]);
  });

  it('inserts a safe same-origin file reference and page asset together', async () => {
    const attachmentId = '123e4567-e89b-42d3-a456-426614174000';
    vi.mocked(api.attachPageAsset).mockResolvedValue({
      page_id: 'p1', attachment_id: attachmentId, position: 0, caption: null, created_at_ms: 2
    });

    await expect(spaceState.addAssetReference({
      attachment_id: attachmentId, name: 'diagram.png', media_type: 'image/png'
    })).resolves.toBe(true);

    expect(api.attachPageAsset).toHaveBeenCalledWith('p1', { attachment_id: attachmentId, caption: null });
    expect(spaceState.draftBody).toContain('![diagram.png](/api/v1/attachments/' + attachmentId + ')');
    expect(spaceState.current?.assets[0].attachment_id).toBe(attachmentId);
  });
});
