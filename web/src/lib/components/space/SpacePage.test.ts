import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';

vi.mock('../../space-api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../space-api')>();
  return { ...actual, createPageChat: vi.fn(), getPage: vi.fn(), listPageChats: vi.fn(), listPageProposals: vi.fn(), listPageRevisions: vi.fn(), listPageSources: vi.fn(), listPages: vi.fn() };
});

import * as api from '../../space-api';
import { router } from '../../router.svelte';
import { spaceState } from '../../space-state.svelte';
import SpacePage from './SpacePage.svelte';
import type { PageChatSummary, PageDetail } from '../../space-api';

const page: PageDetail = {
  id: 'page-1', parent_id: null, title: 'Draft page', body_md: 'Saved body', revision: 1,
  created_at_ms: 1, updated_at_ms: 1, archived_at_ms: null, auto_apply: false, last_refresh_at_ms: null, path: [], assets: []
};

/** Space M014: the page details are a drawer the owner opens on demand. */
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
