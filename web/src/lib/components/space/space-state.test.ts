import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';

vi.mock('../../space-api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../space-api')>();
  return {
    ...actual,
    archivePage: vi.fn(),
    attachPageAsset: vi.fn(),
    getPage: vi.fn(),
    listPageRevisions: vi.fn(),
    listPageWatches: vi.fn(),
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
import PageTree from './PageTree.svelte';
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
  vi.mocked(api.listPageWatches).mockReset().mockResolvedValue([]);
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

  it('opens the portalled row menu by keyboard and disables moves at the sibling edges', async () => {
    const first: PageSummary = { ...page, id: 'first', title: 'First' };
    const second: PageSummary = { ...page, id: 'second', title: 'Second' };
    spaceState.pages = [first, second];
    const { getByRole } = render(PageTree, { props: {
      roots: buildPageTree(spaceState.pages), selectedId: 'first', onSelect: vi.fn()
    } });
    const trigger = getByRole('button', { name: 'Actions for First' });

    trigger.focus();
    await fireEvent.keyDown(trigger, { key: 'ArrowDown', code: 'ArrowDown' });
    const menu = await screen.findByRole('menu');
    expect(screen.getByRole('menuitem', { name: 'Move up' }).getAttribute('aria-disabled')).toBe('true');
    expect(screen.getByRole('menuitem', { name: 'Move down' }).getAttribute('aria-disabled')).not.toBe('true');

    await fireEvent.keyDown(menu, { key: 'Escape', code: 'Escape' });
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull());
    await waitFor(() => expect(document.activeElement).toBe(trigger));
  });

  it('keeps Restore in the archived row menu and disables archived reordering', async () => {
    const archived: PageSummary = { ...page, id: 'archived', title: 'Archived', archived_at_ms: 5 };
    const onRestore = vi.fn();
    render(PageTree, { props: {
      roots: buildPageTree([archived]), selectedId: null, showArchived: true, onSelect: vi.fn(), onRestore
    } });

    await fireEvent.click(screen.getByRole('button', { name: 'Actions for Archived' }));
    await screen.findByRole('menu');
    expect(screen.getByRole('menuitem', { name: 'Move up' }).getAttribute('aria-disabled')).toBe('true');
    expect(screen.getByRole('menuitem', { name: 'Move down' }).getAttribute('aria-disabled')).toBe('true');
    await fireEvent.click(screen.getByRole('menuitem', { name: 'Restore' }));
    expect(onRestore).toHaveBeenCalledWith('archived');
  });

  it('calls the reorder API and keeps focus on the moved tree row', async () => {
    const first: PageSummary = { ...page, id: 'first', title: 'First' };
    const second: PageSummary = { ...page, id: 'second', title: 'Second' };
    spaceState.pages = [first, second];
    vi.mocked(api.reorderPage).mockResolvedValue([second, first]);
    const props = { selectedId: 'first', onSelect: vi.fn() };
    const view = render(PageTree, { props: { roots: spaceState.tree, ...props } });

    await fireEvent.click(screen.getByRole('button', { name: 'Actions for First' }));
    await fireEvent.click(screen.getByRole('menuitem', { name: 'Move down' }));
    await waitFor(() => expect(api.reorderPage).toHaveBeenCalledWith('first', 'down'));
    await waitFor(() => expect(spaceState.pages.map(item => item.id)).toEqual(['second', 'first']));
    await view.rerender({ roots: spaceState.tree, ...props });

    expect(screen.getAllByRole('treeitem').map(item => item.getAttribute('data-page-id'))).toEqual(['second', 'first']);
    await waitFor(() => expect(document.activeElement?.getAttribute('data-page-id')).toBe('first'));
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

describe('Space M007 live head', () => {
  const agentRevision = {
    page_id: 'p1', revision: 2, title: 'Page one', body_md: 'Original\n\nAdded by the agent.',
    author_kind: 'agent' as const, author_id: null, note: null, source_run_id: null, created_at_ms: 2
  };

  beforeEach(() => {
    spaceState.draftBaseBody = page.body_md;
    spaceState.headNotice = '';
  });

  it('reloads a clean page and names the writer', async () => {
    spaceState.draftTitle = page.title;
    spaceState.draftBody = page.body_md;
    vi.mocked(api.getPage).mockResolvedValue({ ...page, revision: 2, body_md: agentRevision.body_md });
    vi.mocked(api.listPageRevisions).mockResolvedValue([agentRevision]);

    expect(await spaceState.pollHead()).toBe('reloaded');
    expect(spaceState.current?.revision).toBe(2);
    expect(spaceState.draftBody).toBe(agentRevision.body_md);
    expect(spaceState.headNotice).toContain('The agent');
    expect(spaceState.headNotice).toContain('revision 2');
  });

  it('folds an append-only write into a dirty draft', async () => {
    spaceState.draftBody = 'Original\nOwner edit.';
    vi.mocked(api.getPage).mockResolvedValue({ ...page, revision: 2, body_md: 'Original\n\nAdded by the agent.' });
    vi.mocked(api.listPageRevisions).mockResolvedValue([agentRevision]);

    expect(await spaceState.pollHead()).toBe('merged');
    expect(spaceState.draftBody).toBe('Original\nOwner edit.\n\nAdded by the agent.');
    expect(spaceState.current?.revision).toBe(2);
    expect(spaceState.headNotice).toContain('appended to your draft');
  });

  it('leaves a dirty draft alone and shows the conflict when the write is not an append', async () => {
    spaceState.draftBody = 'Original\nOwner edit.';
    vi.mocked(api.getPage).mockResolvedValue({ ...page, revision: 2, body_md: 'Rewritten from the top.' });
    vi.mocked(api.listPageRevisions).mockResolvedValue([agentRevision]);

    expect(await spaceState.pollHead()).toBe('conflict');
    expect(spaceState.draftBody).toBe('Original\nOwner edit.');
    expect(spaceState.conflict?.currentRevision).toBe(2);
  });

  it('records nothing when the head cannot be read', async () => {
    spaceState.draftBody = 'Original\nOwner edit.';
    vi.mocked(api.getPage).mockRejectedValue(new Error('offline'));

    expect(await spaceState.pollHead()).toBe('unchanged');
    expect(spaceState.draftBody).toBe('Original\nOwner edit.');
    expect(spaceState.headNotice).toBe('');
    expect(spaceState.conflict).toBe(null);
  });

  it('names a bot by the page watch list', async () => {
    spaceState.draftTitle = page.title;
    spaceState.draftBody = page.body_md;
    vi.mocked(api.getPage).mockResolvedValue({ ...page, revision: 2, body_md: agentRevision.body_md });
    vi.mocked(api.listPageRevisions).mockResolvedValue([{ ...agentRevision, author_kind: 'bot', author_id: 'bot-7' }]);
    vi.mocked(api.listPageWatches).mockResolvedValue([{ page_id: 'p1', bot_id: 'bot-7', bot_name: 'Scribe', enabled: true }]);

    expect(await spaceState.pollHead()).toBe('reloaded');
    expect(spaceState.headNotice).toContain('Scribe');
  });

  function deferred<T>() {
    let resolve!: (value: T) => void;
    const promise = new Promise<T>(res => { resolve = res; });
    return { promise, resolve };
  }

  it('drops a head read that resumes after a newer head was adopted', async () => {
    spaceState.draftTitle = page.title;
    spaceState.draftBody = page.body_md;
    const author = deferred<import('../../space-api').PageRevision[]>();
    vi.mocked(api.getPage).mockResolvedValue({ ...page, revision: 2, body_md: agentRevision.body_md });
    vi.mocked(api.listPageRevisions).mockReturnValueOnce(author.promise);

    const polling = spaceState.pollHead();
    await vi.waitFor(() => expect(api.listPageRevisions).toHaveBeenCalledTimes(1));
    await spaceState.adoptHead({ ...page, revision: 3, body_md: 'Newest body' });
    author.resolve([agentRevision]);

    await expect(polling).resolves.toBe('unchanged');
    expect(spaceState.current?.revision).toBe(3);
    expect(spaceState.draftBody).toBe('Newest body');
    expect(spaceState.headNotice).toBe('');
  });

  it('drops an older poll when a newer poll finishes first', async () => {
    spaceState.draftTitle = page.title;
    spaceState.draftBody = page.body_md;
    const firstHead = deferred<PageDetail>();
    const secondHead = deferred<PageDetail>();
    vi.mocked(api.getPage).mockReturnValueOnce(firstHead.promise).mockReturnValueOnce(secondHead.promise);
    vi.mocked(api.listPageRevisions).mockResolvedValue([agentRevision]);

    const first = spaceState.pollHead();
    const second = spaceState.pollHead();
    secondHead.resolve({ ...page, revision: 3, body_md: 'Newer body' });
    await expect(second).resolves.toBe('reloaded');
    firstHead.resolve({ ...page, revision: 2, body_md: agentRevision.body_md });

    await expect(first).resolves.toBe('unchanged');
    expect(spaceState.current?.revision).toBe(3);
    expect(spaceState.draftBody).toBe('Newer body');
  });

  it('ignores an adopted head for another page or an older revision', async () => {
    spaceState.current = { ...page, revision: 3, body_md: 'Current' };

    await spaceState.adoptHead({ ...page, id: 'other', revision: 4, body_md: 'Wrong page' });
    await spaceState.adoptHead({ ...page, revision: 2, body_md: 'Older' });

    expect(spaceState.current?.id).toBe('p1');
    expect(spaceState.current?.revision).toBe(3);
    expect(spaceState.current?.body_md).toBe('Current');
  });
});
