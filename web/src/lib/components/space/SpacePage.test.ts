import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';

vi.mock('../../space-api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../space-api')>();
  return { ...actual, createPageChat: vi.fn(), getPage: vi.fn(), listPageChats: vi.fn(), listPageProposals: vi.fn(), listPageRevisions: vi.fn(), listPageSources: vi.fn(), listPages: vi.fn() };
});

import * as api from '../../space-api';
import { router } from '../../router.svelte';
import { libraryState } from '../../library-state.svelte';
import { spaceState } from '../../space-state.svelte';
import SpacePage from './SpacePage.svelte';
import type { PageChatSummary, PageDetail } from '../../space-api';

const page: PageDetail = {
  id: 'page-1', parent_id: null, title: 'Draft page', body_md: 'Saved body', revision: 1,
  created_at_ms: 1, updated_at_ms: 1, archived_at_ms: null, auto_apply: false, last_refresh_at_ms: null, path: [], assets: []
};

/** The page details are a drawer the owner opens on demand. */
async function openDetails(): Promise<void> {
  if (!document.querySelector('.space-details')) {
    await fireEvent.click(screen.getByRole('button', { name: /^Details$/ }));
  }
  expect(document.querySelector('.space-details')).not.toBeNull();
}

beforeEach(() => {
  spaceState.pages = [page];
  spaceState.current = { ...page };
  spaceState.draftTitle = page.title;
  spaceState.draftBody = page.body_md;
  spaceState.pageChats = [];
  spaceState.sources = [];
  spaceState.proposals = [];
  spaceState.proposalBaseRevisions = [];
  spaceState.sourcesError = '';
  spaceState.proposalsError = '';
  spaceState.loadingSources = false;
  spaceState.loadingProposals = false;
  spaceState.appliedProposalRevision = null;
  spaceState.pageChatsPageId = page.id;
  spaceState.loadingPageChats = false;
  spaceState.pageChatsError = '';
  spaceState.error = '';
  spaceState.conflict = null;
  vi.mocked(api.createPageChat).mockReset().mockResolvedValue({
    id: 'new-chat', title: 'New chat', created_at_ms: 2, updated_at_ms: 2
  });
  vi.mocked(api.getPage).mockReset().mockResolvedValue({ ...page });
  vi.mocked(api.listPageChats).mockReset().mockResolvedValue([]);
  vi.mocked(api.listPageProposals).mockReset().mockResolvedValue([]);
  vi.mocked(api.listPageRevisions).mockReset().mockResolvedValue([]);
  vi.mocked(api.listPageSources).mockReset().mockResolvedValue([]);
  vi.mocked(api.listPages).mockReset().mockResolvedValue([page]);
  vi.spyOn(router, 'navigate').mockImplementation(() => {});
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  spaceState.current = null;
  spaceState.pages = [];
  spaceState.pageChats = [];
  spaceState.sources = [];
  spaceState.proposals = [];
  spaceState.proposalBaseRevisions = [];
  spaceState.appliedProposalRevision = null;
  spaceState.pageChatsPageId = null;
  spaceState.draftTitle = '';
  spaceState.draftBody = '';
  spaceState.error = '';
  spaceState.conflict = null;
});

describe('Space page chats', () => {
  it('creates a page chat and navigates without discarding the page or draft', async () => {
    spaceState.draftBody = 'Unsaved editor draft';
    render(SpacePage, { props: { view: 'pages', pageId: page.id, assetId: null } });

    await openDetails();
    await fireEvent.click(screen.getByRole('button', { name: 'Ask about this page' }));

    expect(api.createPageChat).toHaveBeenCalledWith(page.id);
    expect(router.navigate).toHaveBeenCalledWith('/chat/new-chat');
    expect(spaceState.current?.id).toBe(page.id);
    expect(spaceState.draftBody).toBe('Unsaved editor draft');
  });

  it('links back to the page chat carried in the route', async () => {
    render(SpacePage, { props: { view: 'pages', pageId: page.id, assetId: null, conversationId: 'route-chat' } });

    const link = screen.getByRole('link', { name: 'Open page chat' });
    expect(link.getAttribute('href')).toBe('#/chat/route-chat');
  });

  it('opens a listed page chat in the ordinary chat route', async () => {
    const chat: PageChatSummary = { id: 'listed-chat', title: 'Existing page chat', created_at_ms: 1, updated_at_ms: 3 };
    // Opening a page re-reads its chats, so the list comes from the API.
    vi.mocked(api.listPageChats).mockResolvedValue([chat]);
    render(SpacePage, { props: { view: 'pages', pageId: page.id, assetId: null } });

    await openDetails();
    await fireEvent.click(await screen.findByRole('button', { name: 'Existing page chat' }));

    expect(router.navigate).toHaveBeenCalledWith('/chat/listed-chat');
  });
});

describe('Space page head polling', () => {
  it('does not overlap polls while a head read is in flight', async () => {
    // A dirty draft keeps the mount open from re-reading the head, so the
    // poll is the only caller of getPage in this test.
    spaceState.draftBody = 'Unsaved editor draft';
    // The Library list is unrelated to head polling, so keep its loader out.
    vi.spyOn(libraryState, 'load').mockResolvedValue(undefined);
    let resolveHead!: (value: PageDetail) => void;
    const pending = new Promise<PageDetail>(resolve => { resolveHead = resolve; });
    vi.mocked(api.getPage).mockReturnValueOnce(pending).mockResolvedValueOnce({ ...page });
    const descriptor = Object.getOwnPropertyDescriptor(document, 'hidden');
    Object.defineProperty(document, 'hidden', { configurable: true, get: () => false });
    try {
      render(SpacePage, { props: { view: 'pages', pageId: page.id, assetId: null } });
      document.dispatchEvent(new Event('visibilitychange'));
      expect(api.getPage).toHaveBeenCalledTimes(1);

      // A second visible signal while the first read is still pending is ignored.
      document.dispatchEvent(new Event('visibilitychange'));
      expect(api.getPage).toHaveBeenCalledTimes(1);

      resolveHead({ ...page });
      await new Promise(resolve => setTimeout(resolve, 0));
      document.dispatchEvent(new Event('visibilitychange'));
      await waitFor(() => expect(api.getPage).toHaveBeenCalledTimes(2));
    } finally {
      if (descriptor) Object.defineProperty(document, 'hidden', descriptor);
      else delete (document as unknown as { hidden?: boolean }).hidden;
    }
  });
});
