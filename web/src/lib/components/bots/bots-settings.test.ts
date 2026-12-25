import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, within } from '@testing-library/svelte';

vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return {
    ...actual,
    bots: vi.fn(),
    botChecks: vi.fn(),
    botWakes: vi.fn(),
    patchBot: vi.fn(),
    tempIncreaseBot: vi.fn(),
    wakeBot: vi.fn(),
    getBotCapabilities: vi.fn()
  };
});

import SettingsPage from '../settings/SettingsPage.svelte';
import * as api from '../../api';
import { app } from '../../app-state.svelte';
import { router } from '../../router.svelte';
import { botsState } from '../../bots-state.svelte';
import { confirmDialog } from '../../confirm.svelte';
import { formatAbsoluteTimestamp, formatDayDivider } from '../../format';
import type { BotRecord, BotWakeRecord } from '../../api';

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
    daily_token_budget: 500_000_000,
    temp_budget_extra: 0,
    temp_budget_until_ms: null,
    usage_today: 0,
    allowance_today: 500_000_000,
    remaining_today: 500_000_000,
    budget_paused: false,
    ...overrides
  };
}

function wake(overrides: Partial<BotWakeRecord> = {}): BotWakeRecord {
  return {
    id: 'w1',
    attempt: 0,
    retry_of: null,
    bot_id: 'b1',
    trigger: 'manual',
    reason: 'Owner requested a wake.',
    state: 'queued',
    scheduled_for_ms: 100,
    claimed_at_ms: null,
    started_at_ms: null,
    finished_at_ms: null,
    run_id: null,
    error_code: null,
    error_message: null,
    created_at_ms: 100,
    ...overrides
  };
}

beforeEach(() => {
  router.route = { name: 'settings', section: 'bots' };
  vi.mocked(api.bots).mockResolvedValue([]);
  vi.mocked(api.botChecks).mockResolvedValue([]);
  vi.mocked(api.botWakes).mockResolvedValue([]);
  vi.mocked(api.patchBot).mockResolvedValue(bot());
  vi.mocked(api.tempIncreaseBot).mockResolvedValue(bot());
  vi.mocked(api.wakeBot).mockResolvedValue(wake());
  vi.mocked(api.getBotCapabilities).mockResolvedValue({ bot_id: 'b1', autonomous: false, servers: [], denied: [], granted: [] });
  botsState.bots = [];
  botsState.loading = false;
  botsState.error = '';
  botsState.actionBusy = '';
  botsState.wakeHistory = {};
  botsState.wakeHistoryLoading = {};
  botsState.wakeHistoryError = {};
  botsState.checksByBot = {};
  botsState.checksLoading = {};
  botsState.checksError = {};
  botsState.checkBusy = {};
  botsState.checkActionError = {};
  app.online = false;
  app.plugins = [];
  vi.spyOn(app, 'loadAttachmentStorage').mockResolvedValue();
});

afterEach(() => {
  cleanup();
  router.route = { name: 'chat', conversationId: null };
  confirmDialog.cancel();
  vi.restoreAllMocks();
  botsState.bots = [];
  botsState.loading = false;
  botsState.error = '';
  botsState.actionBusy = '';
  botsState.wakeHistory = {};
  botsState.wakeHistoryLoading = {};
  botsState.wakeHistoryError = {};
  botsState.checksByBot = {};
  botsState.checksLoading = {};
  botsState.checksError = {};
  botsState.checkBusy = {};
  botsState.checkActionError = {};
});

describe('Settings Bots subsection', () => {
  it('lists active, paused and retired bots with their state', () => {
    botsState.bots = [
      bot({ id: 'a', name: 'Ada', onboarding: 'pending' }),
      bot({ id: 'p', name: 'Bea', state: 'paused' }),
      bot({ id: 'r', name: 'Old Friend', state: 'retired', retired_at_ms: 5 })
    ];
    render(SettingsPage);

    expect(screen.getByRole('heading', { name: 'Bots' })).toBeTruthy();
    expect(screen.getByText('Ada')).toBeTruthy();
    expect(screen.getByText('Bea')).toBeTruthy();
    expect(screen.getByText('Old Friend')).toBeTruthy();
    expect(screen.getByText('Paused')).toBeTruthy();
    expect(within(screen.getByRole('list', { name: 'Retired bots' })).getByText('Retired')).toBeTruthy();
    expect(screen.getByText(/Onboarding pending/)).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Pause Ada' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Resume Bea' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Re-enlist Old Friend' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Delete Old Friend permanently' })).toBeTruthy();
  });

  it('disables New bot with a visible explanation at three non-retired bots', () => {
    botsState.bots = [
      bot({ id: 'a', name: 'Ada' }),
      bot({ id: 'b', name: 'Bea', state: 'paused' }),
      bot({ id: 'c', name: 'Cid' }),
      bot({ id: 'r', name: 'Old Friend', state: 'retired', retired_at_ms: 5 })
    ];
    render(SettingsPage);

    const create = screen.getByRole('button', { name: 'New bot' }) as HTMLButtonElement;
    expect(create.disabled).toBe(true);
    expect(screen.getByText(/Three bots already exist/)).toBeTruthy();
  });

  it('disables every bot action while one bot action is in flight', () => {
    botsState.bots = [bot({ id: 'a', name: 'Ada' }), bot({ id: 'b', name: 'Bea' })];
    botsState.actionBusy = 'a';
    render(SettingsPage);

    expect((screen.getByRole('button', { name: 'New bot' }) as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByRole('button', { name: 'Pause Bea' }) as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByRole('button', { name: 'Retire Bea' }) as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByRole('button', { name: 'Wake now for Bea' }) as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByRole('button', { name: 'Pause Ada' }) as HTMLButtonElement).disabled).toBe(true);
  });

  it('keeps New bot enabled below the cap and delegates creation', async () => {
    const create = vi.spyOn(app, 'createBot').mockResolvedValue(bot());
    botsState.bots = [bot({ id: 'a', name: 'Ada' })];
    render(SettingsPage);

    const button = screen.getByRole('button', { name: 'New bot' }) as HTMLButtonElement;
    expect(button.disabled).toBe(false);
    await fireEvent.click(button);

    expect(create).toHaveBeenCalledTimes(1);
  });

  it('names the conversation, history, workspace files and memory before deleting permanently', async () => {
    const remove = vi.spyOn(app, 'deleteBot').mockResolvedValue(true);
    const ask = vi.spyOn(confirmDialog, 'ask').mockResolvedValue(false);
    botsState.bots = [bot({ id: 'r', name: 'Old Friend', state: 'retired', retired_at_ms: 5 })];
    render(SettingsPage);

    await fireEvent.click(screen.getByRole('button', { name: 'Delete Old Friend permanently' }));

    expect(ask).toHaveBeenCalledTimes(1);
    const options = ask.mock.calls[0][0];
    expect(options.title).toContain('Old Friend');
    expect(options.message).toMatch(/conversation/i);
    expect(options.message).toMatch(/history/i);
    expect(options.message).toMatch(/workspace/i);
    expect(options.message).toMatch(/memory/i);
    expect(options.danger).toBe(true);
    expect(remove).not.toHaveBeenCalled();
  });

  it('deletes only after confirmation', async () => {
    const remove = vi.spyOn(app, 'deleteBot').mockResolvedValue(true);
    vi.spyOn(confirmDialog, 'ask').mockResolvedValue(true);
    botsState.bots = [bot({ id: 'r', name: 'Old Friend', state: 'retired', retired_at_ms: 5 })];
    render(SettingsPage);

    await fireEvent.click(screen.getByRole('button', { name: 'Delete Old Friend permanently' }));

    expect(remove).toHaveBeenCalledWith('r');
  });

  it('retires through a simple confirmation', async () => {
    const retire = vi.spyOn(app, 'retireBot').mockResolvedValue(true);
    const ask = vi.spyOn(confirmDialog, 'ask').mockResolvedValue(false);
    botsState.bots = [bot({ id: 'a', name: 'Ada' })];
    render(SettingsPage);

    await fireEvent.click(screen.getByRole('button', { name: 'Retire Ada' }));

    expect(ask).toHaveBeenCalledTimes(1);
    const options = ask.mock.calls[0][0];
    expect(options.title).toContain('Ada');
    expect(options.danger).toBeFalsy();
    expect(retire).not.toHaveBeenCalled();
  });

  it('saves the daily budget field and summarises today’s allowance', async () => {
    const row = bot({ usage_today: 1_200, remaining_today: 499_998_800 });
    botsState.bots = [row];
    const updated = bot({
      usage_today: 1_200,
      daily_token_budget: 750_000_000,
      allowance_today: 750_000_000,
      remaining_today: 749_998_800
    });
    vi.mocked(api.patchBot).mockResolvedValue(updated);
    vi.mocked(api.bots).mockResolvedValue([updated]);
    const { container } = render(SettingsPage);

    expect(container.textContent).toContain('1,200 used of 500,000,000 allowed');
    const input = screen.getByLabelText('Daily token budget for Ada') as HTMLInputElement;
    expect(input.value).toBe('500000000');
    await fireEvent.input(input, { target: { value: '750000000' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save daily budget for Ada' }));

    await vi.waitFor(() =>
      expect(api.patchBot).toHaveBeenCalledWith('b1', { daily_token_budget: 750_000_000 })
    );
    expect(api.bots).toHaveBeenCalledTimes(1);
  });

  it('states that the budget is per local day and cached tokens are not charged', () => {
    botsState.bots = [bot({ name: 'Ada' })];
    const { container } = render(SettingsPage);

    expect(container.textContent).toContain('The budget is per local day.');
    expect(container.textContent).toContain('Cached tokens are recorded but not charged.');
    expect(container.textContent).toContain('Today: 0 used of 500,000,000 allowed');
    expect(container.textContent).toContain('500,000,000 remaining');
  });

  it('shows calls that reported no usage next to today’s usage', () => {
    botsState.bots = [
      bot({ id: 'a', name: 'Ada', usage_today: 1_200, unmetered_today: 4 }),
      bot({ id: 'b', name: 'Bea', unmetered_today: 1 })
    ];
    const { container } = render(SettingsPage);

    expect(container.textContent).toContain('1,200 used of 500,000,000 allowed');
    expect(container.textContent).toContain(
      '4 calls reported no usage today. They are recorded but cannot be charged.'
    );
    expect(container.textContent).toContain(
      '1 call reported no usage today. They are recorded but cannot be charged.'
    );
  });

  it('hides the unmetered count at zero and when the server omits it', () => {
    botsState.bots = [
      bot({ id: 'a', name: 'Ada', unmetered_today: 0 }),
      bot({ id: 'b', name: 'Bea' })
    ];
    const { container } = render(SettingsPage);

    expect(container.textContent).toContain('Today: 0 used of 500,000,000 allowed');
    expect(container.textContent).not.toContain('reported no usage today');
    expect(container.textContent).not.toContain('They are recorded but cannot be charged.');
  });

  it('shows memory work tokens beside today’s usage', () => {
    botsState.bots = [
      bot({ id: 'a', name: 'Ada', memory_work_tokens_today: 1_800, memory_work_calls_today: 3 })
    ];
    const { container } = render(SettingsPage);

    expect(container.textContent).toContain(
      'Background memory work: 1,800 tokens across 3 calls today. Already included above.'
    );
  });

  it('hides memory work at zero and when the server omits it', () => {
    botsState.bots = [bot({ id: 'b', name: 'Bea' })];
    const { container } = render(SettingsPage);

    expect(container.textContent).not.toContain('Background memory work:');
  });

  it('shows a temporary increase with its local expiry and applies a new one', async () => {
    const until = new Date(2026, 10, 14, 0, 0, 0).getTime();
    const row = bot({
      temp_budget_extra: 1_500_000,
      temp_budget_until_ms: until,
      allowance_today: 501_500_000,
      remaining_today: 501_500_000
    });
    botsState.bots = [row];
    const updated = bot({
      temp_budget_extra: 2_000_000,
      temp_budget_until_ms: until,
      allowance_today: 502_000_000,
      remaining_today: 502_000_000
    });
    vi.mocked(api.tempIncreaseBot).mockResolvedValue(updated);
    vi.mocked(api.bots).mockResolvedValue([updated]);
    const { container } = render(SettingsPage);

    const expiry = new Date(until).toLocaleString(undefined, {
      year: 'numeric',
      month: 'short',
      day: 'numeric',
      hour: 'numeric',
      minute: '2-digit'
    });
    expect(container.textContent).toContain('Temporary increase: 1,500,000 tokens');
    expect(container.textContent).toContain(expiry);

    const input = screen.getByLabelText('Temporary increase for Ada') as HTMLInputElement;
    await fireEvent.input(input, { target: { value: '2000000' } });
    await fireEvent.click(
      screen.getByRole('button', { name: 'Apply temporary increase for Ada' })
    );

    await vi.waitFor(() =>
      expect(api.tempIncreaseBot).toHaveBeenCalledWith('b1', 2_000_000)
    );
  });

  it('disables Resume out of budget and explains how to recover', () => {
    botsState.bots = [
      bot({
        name: 'Ada',
        state: 'paused',
        usage_today: 500_000_000,
        remaining_today: 0,
        budget_paused: true
      })
    ];
    const { container } = render(SettingsPage);

    const resume = screen.getByRole('button', { name: 'Resume Ada' }) as HTMLButtonElement;
    expect(resume.disabled).toBe(true);
    expect(resume.title).toContain('Out of budget');
    expect(container.textContent).toContain('Out of budget');
    expect(container.textContent).toContain('Raise the daily budget or add a temporary increase');
  });
});

describe('Settings bot wake panel', () => {
  it('shows the schedule, the daily cap and Wake now for a non-retired bot', () => {
    const at = new Date();
    at.setHours(14, 5, 0, 0);
    botsState.bots = [
      bot({
        id: 'a',
        name: 'Ada',
        next_wake_at_ms: at.getTime(),
        wakes_today: 3,
        wake_cap_per_day: 48
      }),
      bot({ id: 'r', name: 'Old Friend', state: 'retired', retired_at_ms: 5 })
    ];
    render(SettingsPage);

    const panel = screen.getByRole('region', { name: 'Wakes for Ada' });
    expect(within(panel).getByText(`Next wake ${formatDayDivider(at.getTime())}`)).toBeTruthy();
    expect(panel.textContent).toContain('Wakes today 3 / 48');
    expect(screen.getByRole('button', { name: 'Wake now for Ada' })).toBeTruthy();
    expect(screen.queryByRole('region', { name: 'Wakes for Old Friend' })).toBeNull();
  });

  it('shows the default cap and an empty schedule when the row carries neither', () => {
    botsState.bots = [bot({ name: 'Ada' })];
    render(SettingsPage);

    const panel = screen.getByRole('region', { name: 'Wakes for Ada' });
    expect(within(panel).getByText('No wake scheduled')).toBeTruthy();
    expect(panel.textContent).toContain('Wakes today 0 / 288');
  });

  it('disables Wake now for a paused bot and explains why', () => {
    botsState.bots = [bot({ name: 'Bea', state: 'paused' })];
    render(SettingsPage);

    const wakeNow = screen.getByRole('button', { name: 'Wake now for Bea' }) as HTMLButtonElement;
    expect(wakeNow.disabled).toBe(true);
    expect(wakeNow.title).toContain('This bot is paused. Start it before waking it.');

    void fireEvent.click(wakeNow);
    expect(api.wakeBot).not.toHaveBeenCalled();
  });

  it('disables Wake now out of budget and explains how to recover', () => {
    botsState.bots = [
      bot({ name: 'Cid', remaining_today: 0, budget_paused: true })
    ];
    render(SettingsPage);

    const wakeNow = screen.getByRole('button', { name: 'Wake now for Cid' }) as HTMLButtonElement;
    expect(wakeNow.disabled).toBe(true);
    expect(wakeNow.title).toContain('Out of budget for today. Raise the daily budget');
    const panel = screen.getByRole('region', { name: 'Wakes for Cid' });
    expect(within(panel).getByText(/Out of budget for today\. Raise the daily budget/)).toBeTruthy();

    void fireEvent.click(wakeNow);
    expect(api.wakeBot).not.toHaveBeenCalled();
  });

  it('wakes a bot from the panel and refreshes the history', async () => {
    const row = bot({ name: 'Ada' });
    botsState.bots = [row];
    vi.mocked(api.bots).mockResolvedValue([row]);
    render(SettingsPage);
    await vi.waitFor(() => expect(api.botWakes).toHaveBeenCalledTimes(1));

    await fireEvent.click(screen.getByRole('button', { name: 'Wake now for Ada' }));

    await vi.waitFor(() => expect(api.wakeBot).toHaveBeenCalledWith('b1', undefined));
    await vi.waitFor(() => expect(api.botWakes).toHaveBeenCalledTimes(2));
  });

  it('renders recent wakes with local time, trigger, state, error text and a bounded reason', async () => {
    const base = new Date(2026, 10, 13, 9, 30, 0).getTime();
    const longReason = `Investigate the failing build ${'x'.repeat(300)}`;
    vi.mocked(api.botWakes).mockResolvedValue([
      wake({
        id: 'done',
        trigger: 'timer',
        state: 'completed',
        reason: 'Check the inbox',
        scheduled_for_ms: base,
        created_at_ms: base + 2000
      }),
      wake({
        id: 'failed',
        trigger: 'manual',
        state: 'failed',
        reason: longReason,
        error_code: 'run_failed',
        error_message: 'The run failed before it could start.',
        created_at_ms: base + 1000
      }),
      wake({
        id: 'skipped',
        trigger: 'timer',
        state: 'skipped',
        reason: 'No budget remained.',
        error_code: 'budget',
        error_message: 'The daily allowance was spent.',
        created_at_ms: base
      })
    ]);
    botsState.bots = [bot({ name: 'Ada' })];
    render(SettingsPage);

    await vi.waitFor(() => expect(api.botWakes).toHaveBeenCalledWith('b1', 10));
    const list = await screen.findByRole('list', { name: 'Recent wakes for Ada' });
    const rows = within(list).getAllByRole('listitem');
    // Newest first, regardless of the order the server returned.
    expect(rows.map(row => row.getAttribute('data-wake-id'))).toEqual([
      'done',
      'failed',
      'skipped'
    ]);

    expect(within(rows[0]).getByText(formatAbsoluteTimestamp(base + 2000))).toBeTruthy();
    expect(within(rows[0]).getByText('Timer')).toBeTruthy();
    expect(within(rows[0]).getByText('Completed')).toBeTruthy();
    expect(within(rows[0]).getByText('Check the inbox')).toBeTruthy();

    // Failed and skipped rows are labelled in words, not by colour alone.
    expect(within(rows[1]).getByText('Failed')).toBeTruthy();
    expect(within(rows[1]).getByText('The run failed before it could start.')).toBeTruthy();
    expect(within(rows[2]).getByText('Skipped')).toBeTruthy();
    expect(within(rows[2]).getByText(/Out of budget/)).toBeTruthy();
    expect(rows[2].textContent).toContain('The daily allowance was spent.');

    // The reason is bounded in the row and complete in its title.
    const reason = rows[1].querySelector<HTMLElement>('.bot-wake-reason');
    expect(reason).not.toBeNull();
    expect(reason?.getAttribute('title')).toBe(longReason);
    expect(reason?.textContent?.length ?? 0).toBeLessThan(longReason.length);
    expect(reason?.textContent?.endsWith('…')).toBe(true);
  });

  it('states when a bot has no wakes yet', async () => {
    botsState.bots = [bot({ name: 'Ada' })];
    render(SettingsPage);

    expect(await screen.findByText('No wakes yet.')).toBeTruthy();
  });

  it('shows a history error without hiding the wake controls', async () => {
    vi.mocked(api.botWakes).mockRejectedValue(new Error('Wake history is unavailable.'));
    botsState.bots = [bot({ name: 'Ada' })];
    render(SettingsPage);

    expect(await screen.findByText('Wake history is unavailable.')).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Wake now for Ada' })).toBeTruthy();
  });

  it('refreshes an open wake panel on the workspace change signal', async () => {
    const row = bot({ name: 'Ada' });
    botsState.bots = [row];
    vi.mocked(api.bots).mockResolvedValue([row]);
    vi.mocked(api.botWakes).mockResolvedValue([wake()]);
    render(SettingsPage);
    await vi.waitFor(() => expect(api.botWakes).toHaveBeenCalledTimes(1));
    // Wait until the first response is applied; the signal refreshes loaded panels.
    await vi.waitFor(() => expect(botsState.wakesFor('b1')).toHaveLength(1));

    botsState.onWorkspaceChanged('bots');

    await vi.waitFor(() => expect(api.botWakes).toHaveBeenCalledTimes(2));
    expect(screen.getByRole('button', { name: 'Wake now for Ada' })).toBeTruthy();
  });
});
