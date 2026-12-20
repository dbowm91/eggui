import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, within } from '@testing-library/svelte';

vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return {
    ...actual,
    botMemoryProposals: vi.fn(),
    applyMemoryProposal: vi.fn(),
    rejectMemoryProposal: vi.fn(),
    bulkApplyMemoryProposals: vi.fn(),
    bulkRejectMemoryProposals: vi.fn()
  };
});

import BotMemoryProposals from './BotMemoryProposals.svelte';
import * as api from '../../api';
import { app } from '../../app-state.svelte';
import { botsState } from '../../bots-state.svelte';
import { confirmDialog } from '../../confirm.svelte';
import { ApiRequestError, type BotRecord, type MemoryProposalWithExpiry } from '../../api';

function bot(overrides: Partial<BotRecord> = {}): BotRecord {
  return {
    id: 'b1',
    owner_context_enabled: true,
    name: 'Ada',
    icon: 'sparkles',
    color: 'slate',
    conversation_id: 'conv-b1',
    folder_id: 'folder-b1',
    instructions: null,
    onboarding: 'complete',
    state: 'active',
    pause_reason: null,
    created_at_ms: 1,
    updated_at_ms: 1,
    retired_at_ms: null,
    unread_count: 0,
    last_activity_at_ms: null,
    ...overrides
  };
}

function proposal(overrides: Partial<MemoryProposalWithExpiry> = {}): MemoryProposalWithExpiry {
  return {
    id: 'p1',
    bot_id: 'b1',
    folder_id: 'folder-b1',
    action: 'supersede',
    target_memory_id: 'm1',
    title: 'Portal migration moved',
    content: 'The portal migration lands in March.',
    kind: 'fact',
    retrieval_keys: '',
    entities: [],
    importance: 4,
    confidence: 0.8,
    evidence_quote: 'The portal migration now lands in March.',
    evidence_message_id: 'msg-0123456789abcdef',
    evidence_role: 'owner',
    rationale: 'The owner moved the date.',
    requires_owner: false,
    status: 'pending',
    created_at_ms: 1_700_000_000_000,
    resolved_at_ms: null,
    resolution_note: null,
    target_title: 'Portal migration',
    target_content: 'The portal migration lands in April.',
    target_status: 'active',
    ...overrides
  };
}

function seed(proposals: MemoryProposalWithExpiry[], pending = proposals.length) {
  botsState.proposalsByBot = { b1: { pending, proposals } };
  botsState.proposalStatusByBot = { b1: 'pending' };
  botsState.proposalsLoading = {};
  botsState.proposalsError = {};
}

beforeEach(() => {
  vi.mocked(api.botMemoryProposals).mockResolvedValue({ pending: 0, proposals: [] });
  vi.mocked(api.applyMemoryProposal).mockResolvedValue({ status: 'applied', memory_id: 'm2' });
  vi.mocked(api.rejectMemoryProposal).mockResolvedValue({ status: 'rejected' });
  vi.mocked(api.bulkApplyMemoryProposals).mockResolvedValue({ applied: 1 });
  vi.mocked(api.bulkRejectMemoryProposals).mockResolvedValue({ rejected: 1 });
  botsState.proposalsByBot = {};
  botsState.proposalStatusByBot = {};
  botsState.proposalsLoading = {};
  botsState.proposalsError = {};
  botsState.proposalItemErrors = {};
  botsState.actionBusy = '';
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  botsState.proposalsByBot = {};
  botsState.proposalStatusByBot = {};
  botsState.proposalsLoading = {};
  botsState.proposalsError = {};
  botsState.proposalItemErrors = {};
  botsState.actionBusy = '';
});

describe('Memory proposals panel', () => {
  it('states that nothing is waiting when the queue is empty', () => {
    render(BotMemoryProposals, { props: { bot: bot() } });

    const panel = screen.getByRole('region', { name: 'Memory proposals for Ada' });
    expect(panel.textContent).toContain('No memory proposals are waiting for review.');
    expect(within(panel).getByText('0 pending')).toBeTruthy();
  });

  it('shows the candidate, the target it replaces, the quote and the evidence role', () => {
    seed([proposal()]);
    render(BotMemoryProposals, { props: { bot: bot() } });

    const panel = screen.getByRole('region', { name: 'Memory proposals for Ada' });
    const item = panel.querySelector('[data-proposal-id="p1"]') as HTMLElement;
    expect(within(item).getByText('Replace')).toBeTruthy();
    expect(item.textContent).toContain('Portal migration moved');
    expect(item.textContent).toContain('The portal migration lands in March.');
    expect(item.textContent).toContain('Portal migration');
    expect(item.textContent).toContain('The portal migration lands in April.');
    expect(item.querySelector('[data-proposal-quote]')?.textContent?.trim()).toBe(
      'The portal migration now lands in March.'
    );
    expect(item.textContent).toContain('Owner evidence');
    expect(item.textContent).toContain('The owner moved the date.');
    expect(item.querySelector('[data-proposal-protected]')).toBeNull();
    expect(within(panel).getByText('1 pending')).toBeTruthy();
  });

  it('marks a protected target and asks before applying it', async () => {
    seed([proposal({ requires_owner: true })]);
    const ask = vi.spyOn(confirmDialog, 'ask').mockResolvedValue(true);
    render(BotMemoryProposals, { props: { bot: bot() } });

    const item = screen.getByRole('region', { name: 'Memory proposals for Ada' })
      .querySelector('[data-proposal-id="p1"]') as HTMLElement;
    expect(item.querySelector('[data-proposal-protected]')).toBeTruthy();
    await fireEvent.click(
      within(item).getByRole('button', { name: 'Apply memory proposal Portal migration moved' })
    );

    expect(ask).toHaveBeenCalledTimes(1);
    expect(ask.mock.calls[0][0].title).toBe('Replace a protected memory?');
    await vi.waitFor(() =>
      expect(api.applyMemoryProposal).toHaveBeenCalledWith('b1', 'p1', true)
    );
  });

  it('applies an unprotected proposal without asking and refreshes the queue', async () => {
    seed([proposal()]);
    const ask = vi.spyOn(confirmDialog, 'ask').mockResolvedValue(true);
    render(BotMemoryProposals, { props: { bot: bot() } });

    const item = screen.getByRole('region', { name: 'Memory proposals for Ada' })
      .querySelector('[data-proposal-id="p1"]') as HTMLElement;
    await fireEvent.click(
      within(item).getByRole('button', { name: 'Apply memory proposal Portal migration moved' })
    );

    expect(ask).not.toHaveBeenCalled();
    await vi.waitFor(() =>
      expect(api.applyMemoryProposal).toHaveBeenCalledWith('b1', 'p1', false)
    );
    await vi.waitFor(() => expect(api.botMemoryProposals).toHaveBeenCalledWith('b1', 'pending'));
  });

  it('rejects a proposal without touching memory', async () => {
    seed([proposal()]);
    render(BotMemoryProposals, { props: { bot: bot() } });

    const item = screen.getByRole('region', { name: 'Memory proposals for Ada' })
      .querySelector('[data-proposal-id="p1"]') as HTMLElement;
    await fireEvent.click(
      within(item).getByRole('button', { name: 'Reject memory proposal Portal migration moved' })
    );

    await vi.waitFor(() => expect(api.rejectMemoryProposal).toHaveBeenCalledWith('b1', 'p1'));
    expect(api.applyMemoryProposal).not.toHaveBeenCalled();
  });

  it('keeps a resolved proposal visible with its resolution', () => {
    seed(
      [
        proposal({
          status: 'applied',
          resolved_at_ms: 1_700_000_100_000,
          resolution_note: 'applied as memory m2'
        })
      ],
      0
    );
    botsState.proposalStatusByBot = { b1: 'applied' };
    render(BotMemoryProposals, { props: { bot: bot() } });

    const item = screen.getByRole('region', { name: 'Memory proposals for Ada' })
      .querySelector('[data-proposal-id="p1"]') as HTMLElement;
    expect(item.getAttribute('data-proposal-status')).toBe('applied');
    expect(item.textContent).toContain('applied');
    expect(item.textContent).toContain('applied as memory m2');
    expect(
      within(item).queryByRole('button', { name: 'Apply memory proposal Portal migration moved' })
    ).toBeNull();
  });

  it('shows the server sentence when the queue cannot be loaded', () => {
    botsState.proposalsError = { b1: 'The memory proposals could not be loaded.' };
    render(BotMemoryProposals, { props: { bot: bot() } });

    const panel = screen.getByRole('region', { name: 'Memory proposals for Ada' });
    expect(within(panel).getByRole('alert').textContent).toContain(
      'The memory proposals could not be loaded.'
    );
  });

  it('selects all eligible proposals and confirms the selected count before bulk apply', async () => {
    seed([proposal(), proposal({ id: 'p2', title: 'Quarterly plan moved' })]);
    const ask = vi.spyOn(confirmDialog, 'ask').mockResolvedValue(true);
    render(BotMemoryProposals, { props: { bot: bot() } });

    const panel = screen.getByRole('region', { name: 'Memory proposals for Ada' });
    await fireEvent.click(within(panel).getByRole('checkbox', { name: 'Select all unexpired pending proposals' }));
    expect(within(panel).getByText('2 selected')).toBeTruthy();
    await fireEvent.click(within(panel).getByRole('button', { name: 'Apply selected memory proposals' }));

    expect(ask).toHaveBeenCalledTimes(1);
    expect(ask.mock.calls[0][0].title).toContain('2 memory proposals');
    await vi.waitFor(() => expect(api.bulkApplyMemoryProposals).toHaveBeenCalledWith('b1', ['p1', 'p2']));
  });

  it('requires a protected-count owner confirmation before sending a mixed bulk apply', async () => {
    seed([
      proposal({ requires_owner: true }),
      proposal({ id: 'p2', title: 'Quarterly plan moved' })
    ]);
    const ask = vi.spyOn(confirmDialog, 'ask')
      .mockResolvedValueOnce(false)
      .mockResolvedValueOnce(true);
    render(BotMemoryProposals, { props: { bot: bot() } });

    const panel = screen.getByRole('region', { name: 'Memory proposals for Ada' });
    await fireEvent.click(within(panel).getByRole('checkbox', { name: 'Select memory proposal Portal migration moved' }));
    await fireEvent.click(within(panel).getByRole('checkbox', { name: 'Select memory proposal Quarterly plan moved' }));
    await fireEvent.click(within(panel).getByRole('button', { name: 'Apply selected memory proposals' }));

    expect(ask.mock.calls[0][0].message).toContain('1 protected proposal');
    expect(ask.mock.calls[0][0].message).toContain('As the owner, explicitly confirm');
    expect(ask.mock.calls[0][0].confirmLabel).toBe('Confirm and apply 2 proposals');
    expect(api.bulkApplyMemoryProposals).not.toHaveBeenCalled();

    await fireEvent.click(within(panel).getByRole('button', { name: 'Apply selected memory proposals' }));
    await vi.waitFor(() => expect(api.bulkApplyMemoryProposals).toHaveBeenCalledWith('b1', ['p1', 'p2'], true));
  });

  it('bulk rejects a selected proposal after a count-confirmation', async () => {
    seed([proposal()]);
    const ask = vi.spyOn(confirmDialog, 'ask').mockResolvedValue(true);
    render(BotMemoryProposals, { props: { bot: bot() } });

    const panel = screen.getByRole('region', { name: 'Memory proposals for Ada' });
    await fireEvent.click(within(panel).getByRole('checkbox', { name: 'Select memory proposal Portal migration moved' }));
    await fireEvent.click(within(panel).getByRole('button', { name: 'Reject selected memory proposals' }));

    expect(ask.mock.calls[0][0].title).toContain('1 memory proposal');
    await vi.waitFor(() => expect(api.bulkRejectMemoryProposals).toHaveBeenCalledWith('b1', ['p1']));
  });

  it('shows a relative expiry countdown and expiring-soon label', () => {
    seed([proposal({ expires_at_ms: Date.now() + 60 * 60 * 1000 })]);
    render(BotMemoryProposals, { props: { bot: bot() } });

    const item = screen.getByRole('region', { name: 'Memory proposals for Ada' })
      .querySelector('[data-proposal-id="p1"]') as HTMLElement;
    expect(item.querySelector('[data-proposal-expiry]')?.textContent).toContain('Expires in 1h');
    expect(item.querySelector('[data-proposal-expiring-soon]')?.textContent).toBe('Expiring soon');
  });

  it('shows stale reason and removes apply for an expired proposal', () => {
    seed([proposal({ status: 'expired', expires_at_ms: Date.now() - 1, stale_reason: 'target_missing' })], 0);
    botsState.proposalStatusByBot = { b1: 'expired' };
    render(BotMemoryProposals, { props: { bot: bot() } });

    const item = screen.getByRole('region', { name: 'Memory proposals for Ada' })
      .querySelector('[data-proposal-id="p1"]') as HTMLElement;
    expect(item.querySelector('[data-proposal-stale-reason]')?.textContent).toBe('target_missing');
    expect(within(item).queryByRole('button', { name: 'Apply memory proposal Portal migration moved' })).toBeNull();
  });

  it('shows per-item apply errors after an all-or-nothing rollback', async () => {
    seed([proposal()]);
    vi.mocked(api.botMemoryProposals).mockResolvedValue({ pending: 1, proposals: [proposal()] });
    vi.mocked(api.bulkApplyMemoryProposals).mockRejectedValue(new ApiRequestError(
      409,
      'proposal_conflict',
      'The selected proposals could not be applied.',
      undefined,
      { errors: [{ id: 'p1', code: 'target_changed', message: 'The target changed.' }] }
    ));
    vi.spyOn(confirmDialog, 'ask').mockResolvedValue(true);
    render(BotMemoryProposals, { props: { bot: bot() } });

    const panel = screen.getByRole('region', { name: 'Memory proposals for Ada' });
    await fireEvent.click(within(panel).getByRole('checkbox', { name: 'Select memory proposal Portal migration moved' }));
    await fireEvent.click(within(panel).getByRole('button', { name: 'Apply selected memory proposals' }));

    expect(await screen.findByText('target_changed: The target changed.')).toBeTruthy();
  });

  it('disables selection and actions while the bot is busy', () => {
    seed([proposal()]);
    botsState.actionBusy = 'b1';
    render(BotMemoryProposals, { props: { bot: bot() } });

    const panel = screen.getByRole('region', { name: 'Memory proposals for Ada' });
    expect((within(panel).getByRole('checkbox', { name: 'Select memory proposal Portal migration moved' }) as HTMLInputElement).disabled).toBe(true);
    expect((within(panel).getByRole('button', { name: 'Apply selected memory proposals' }) as HTMLButtonElement).disabled).toBe(true);
    expect((within(panel).getByRole('button', { name: 'Apply memory proposal Portal migration moved' }) as HTMLButtonElement).disabled).toBe(true);
  });

  it('switches the status filter through the loader', async () => {
    seed([]);
    render(BotMemoryProposals, { props: { bot: bot() } });

    const panel = screen.getByRole('region', { name: 'Memory proposals for Ada' });
    await fireEvent.click(
      within(panel).getByRole('button', { name: 'Rejected' })
    );
    await vi.waitFor(() =>
      expect(api.botMemoryProposals).toHaveBeenCalledWith('b1', 'rejected')
    );
  });
});
