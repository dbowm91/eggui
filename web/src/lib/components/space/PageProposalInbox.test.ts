import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import PageProposalInbox from './PageProposalInbox.svelte';
import type { PageDetail, PageProposal, PageRevision } from '../../space-api';

afterEach(cleanup);

const page: PageDetail = {
  id: 'page-1', parent_id: null, title: 'Living page', body_md: 'Keep this line\nold line', revision: 2,
  created_at_ms: 1, updated_at_ms: 2, archived_at_ms: null, auto_apply: false, last_refresh_at_ms: null, path: [], assets: []
};
const proposal: PageProposal = {
  id: 'proposal-1', page_id: page.id, base_revision: 1, title: 'Candidate title', body_md: 'Keep this line\nnew line',
  rationale: 'Updated from the declared source.', status: 'pending', created_by_run_id: 'run-1', created_at_ms: 3, decided_at_ms: null
};
const baseRevision: PageRevision = {
  page_id: page.id, revision: 1, title: page.title, body_md: 'Keep this line\nold line',
  author_kind: 'owner', author_id: null, note: null, source_run_id: null, created_at_ms: 1
};

function props(overrides: Partial<{
  page: PageDetail;
  proposals: PageProposal[];
  baseRevisions: PageRevision[];
  applyingId: string | null;
  rejectingId: string | null;
}> = {}) {
  return {
    page, proposals: [proposal], baseRevisions: [baseRevision], loading: false, applyingId: null, rejectingId: null,
    error: '', onReload: vi.fn(), onApply: vi.fn().mockResolvedValue(true), onReject: vi.fn().mockResolvedValue(true),
    ...overrides
  };
}

describe('page proposal inbox', () => {
  it('shows rationale and a base revision diff while disabling a stale proposal', () => {
    render(PageProposalInbox, { props: props() });

    expect(screen.getByText('Updated from the declared source.')).toBeTruthy();
    expect(screen.getByText('old line')).toBeTruthy();
    expect(screen.getByText('new line')).toBeTruthy();
    const apply = screen.getByRole('button', { name: 'Apply' });
    expect((apply as HTMLButtonElement).disabled).toBe(true);
    expect((apply as HTMLButtonElement).title).toContain('older page revision');
  });

  it('allows applying a current proposal and reflects the in-progress state', async () => {
    const onApply = vi.fn().mockResolvedValue(true);
    const { rerender } = render(PageProposalInbox, { props: { ...props({ page: { ...page, revision: 1 } }), onApply } });

    const apply = screen.getByRole('button', { name: 'Apply' });
    expect((apply as HTMLButtonElement).disabled).toBe(false);
    await fireEvent.click(apply);
    expect(onApply).toHaveBeenCalledWith(proposal.id);

    rerender({ ...props({ page: { ...page, revision: 1 }, applyingId: proposal.id }), onApply });
    expect(screen.getByRole('button', { name: 'Applying…' })).toBeTruthy();
    expect((screen.getByRole('button', { name: 'Applying…' }) as HTMLButtonElement).disabled).toBe(true);
  });

  it('removes a rejected proposal from the visible inbox', async () => {
    const onReject = vi.fn().mockResolvedValue(true);
    render(PageProposalInbox, { props: { ...props({ page: { ...page, revision: 1 } }), onReject } });

    await fireEvent.click(screen.getByRole('button', { name: 'Reject' }));
    await waitFor(() => expect(screen.queryByRole('article', { name: 'Proposal: Candidate title' })).toBeNull());
    expect(onReject).toHaveBeenCalledWith(proposal.id);
    expect(screen.getByText('No pending proposals.')).toBeTruthy();
  });
});
