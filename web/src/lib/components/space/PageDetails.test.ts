import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import PageDetails from './PageDetails.svelte';
import type { PageChatSummary, PageDetail, PageRevision } from '../../space-api';

afterEach(cleanup);

const page: PageDetail = {
  id: 'page-1', parent_id: null, title: 'Test page', body_md: '', revision: 2,
  created_at_ms: 1, updated_at_ms: 2, archived_at_ms: null, auto_apply: false, last_refresh_at_ms: null, path: [], assets: []
};

function revision(revisionNumber: number, body: string, overrides: Partial<PageRevision> = {}): PageRevision {
  return {
    page_id: page.id, revision: revisionNumber, title: page.title, body_md: body,
    author_kind: 'owner', author_id: null, note: null, source_run_id: null,
    created_at_ms: revisionNumber, ...overrides
  };
}

function props(overrides: Partial<{
  revisions: PageRevision[];
  chats: PageChatSummary[];
  loadingChats: boolean;
  chatsError: string;
}> = {}) {
  return {
    page, revisions: [], chats: [], libraryAssets: [], loadingRevisions: false,
    loadingChats: false, chatsError: '', creatingChat: false,
    onLoadRevisions: vi.fn(), onLoadChats: vi.fn(), onCreateChat: vi.fn(),
    onOpenChat: vi.fn(), onRestoreRevision: vi.fn(), onRemoveAsset: vi.fn(),
    ...overrides
  };
}

describe('page details', () => {
  it('renders page chats and the empty state', () => {
    const chat: PageChatSummary = { id: 'chat-1', title: 'Review this page', created_at_ms: 1, updated_at_ms: 10 };
    const { rerender } = render(PageDetails, { props: props({ chats: [chat] }) });
    expect(screen.getByRole('button', { name: 'Review this page' })).toBeTruthy();
    expect(screen.getByText(/^Updated /)).toBeTruthy();

    rerender({ ...props(), chats: [] });
    expect(screen.getByText('No chats for this page yet')).toBeTruthy();
  });

  it('shows added and removed lines for the selected revision', async () => {
    render(PageDetails, { props: props({ revisions: [revision(2, 'keep' + String.fromCharCode(10) + 'new line'), revision(1, 'keep' + String.fromCharCode(10) + 'old line')] }) });
    await fireEvent.click(screen.getByRole('button', { name: 'Show diff for revision 2' }));
    expect(screen.getByText('Added')).toBeTruthy();
    expect(screen.getByText('Removed')).toBeTruthy();
    expect(screen.getByText('new line')).toBeTruthy();
    expect(screen.getByText('old line')).toBeTruthy();
  });

  it('discloses when an oversized revision body is cut for diffing', async () => {
    const oversized = 'x'.repeat(128 * 1024 + 20);
    render(PageDetails, { props: props({ revisions: [revision(2, oversized), revision(1, 'before')] }) });
    await fireEvent.click(screen.getByRole('button', { name: 'Show diff for revision 2' }));
    expect(screen.getByText('Revision 2 body was cut at 128 KiB for diffing.')).toBeTruthy();
  });

  it('marks agent revisions and shows the source run id', () => {
    render(PageDetails, { props: props({ revisions: [revision(2, 'updated', { author_kind: 'agent', source_run_id: 'run-42' })] }) });
    expect(screen.getByText('agent')).toBeTruthy();
    expect(screen.getByText('Run run-42')).toBeTruthy();
  });

  it('shows the revision note as the provenance of a change', () => {
    render(PageDetails, { props: props({ revisions: [revision(2, 'updated', { note: 'Checked: alpha' })] }) });
    expect(screen.getByText('Checked: alpha')).toBeTruthy();
  });

  it('marks a bot revision with the bot id', () => {
    render(PageDetails, { props: props({ revisions: [revision(2, 'updated', { author_kind: 'bot', author_id: 'bot-7', source_run_id: 'run-9' })] }) });
    expect(screen.getByText('bot')).toBeTruthy();
    expect(screen.getByText('Bot bot-7')).toBeTruthy();
    expect(screen.getByText('Run run-9')).toBeTruthy();
  });
});
