import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, within } from '@testing-library/svelte';

vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return {
    ...actual,
    botMemoryProposals: vi.fn(),
    applyMemoryProposal: vi.fn(),
    rejectMemoryProposal: vi.fn()
  };
});

import BotMemoryProposals from './BotMemoryProposals.svelte';
import * as api from '../../api';
import { app } from '../../app-state.svelte';
import { botsState } from '../../bots-state.svelte';
import { confirmDialog } from '../../confirm.svelte';
import type { BotRecord, MemoryProposal } from '../../api';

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

function proposal(overrides: Partial<MemoryProposal> = {}): MemoryProposal {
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

function seed(proposals: MemoryProposal[], pending = proposals.length) {
  botsState.proposalsByBot = { b1: { pending, proposals } };
  botsState.proposalStatusByBot = { b1: 'pending' };
  botsState.proposalsLoading = {};
  botsState.proposalsError = {};
}

beforeEach(() => {
  vi.mocked(api.botMemoryProposals).mockResolvedValue({ pending: 0, proposals: [] });
  vi.mocked(api.applyMemoryProposal).mockResolvedValue({ status: 'applied', memory_id: 'm2' });
  vi.mocked(api.rejectMemoryProposal).mockResolvedValue({ status: 'rejected' });
  botsState.proposalsByBot = {};
  botsState.proposalStatusByBot = {};
  botsState.proposalsLoading = {};
  botsState.proposalsError = {};
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  botsState.proposalsByBot = {};
  botsState.proposalStatusByBot = {};
  botsState.proposalsLoading = {};
  botsState.proposalsError = {};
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
