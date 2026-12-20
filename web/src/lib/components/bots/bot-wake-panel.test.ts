import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, within } from '@testing-library/svelte';

vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return {
    ...actual,
    bots: vi.fn(),
    botWakes: vi.fn(),
    patchBot: vi.fn(),
    wakeBot: vi.fn()
  };
});

import BotWakePanel from './BotWakePanel.svelte';
import * as api from '../../api';
import { formatAbsoluteTimestamp } from '../../format';
import { BOT_WAKE_CAP_INVALID_MESSAGE, botsState } from '../../bots-state.svelte';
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
    heartbeat_at_ms: null,
    finished_at_ms: null,
    run_id: null,
    error_code: null,
    error_message: null,
    created_at_ms: 100,
    ...overrides
  };
}

async function renderWakes(rows: BotWakeRecord[]): Promise<HTMLElement> {
  vi.mocked(api.botWakes).mockResolvedValue(rows);
  render(BotWakePanel, { props: { bot: bot() } });
  return screen.findByRole('list', { name: 'Recent wakes for Ada' });
}

beforeEach(() => {
  vi.mocked(api.bots).mockResolvedValue([]);
  vi.mocked(api.botWakes).mockResolvedValue([]);
  vi.mocked(api.patchBot).mockResolvedValue(bot());
  vi.mocked(api.wakeBot).mockResolvedValue(wake());
  botsState.bots = [];
  botsState.loading = false;
  botsState.error = '';
  botsState.actionBusy = '';
  botsState.wakeHistory = {};
  botsState.wakeHistoryLoading = {};
  botsState.wakeHistoryError = {};
  botsState.wakeCapError = {};
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  botsState.bots = [];
  botsState.loading = false;
  botsState.error = '';
  botsState.actionBusy = '';
  botsState.wakeHistory = {};
  botsState.wakeHistoryLoading = {};
  botsState.wakeHistoryError = {};
  botsState.wakeCapError = {};
});

describe('Settings bot wake panel duration and watchdog copy', () => {
  it('describes a running wake under a minute in words', async () => {
    const now = Date.now();
    const list = await renderWakes([
      wake({
        state: 'running',
        started_at_ms: now - 20_000,
        heartbeat_at_ms: now - 10_000
      })
    ]);

    expect(within(list).getByText('running for less than a minute')).toBeTruthy();
    expect(within(list).queryByText(/running for \d+ minute/)).toBeNull();
  });

  it('shows the running duration in whole minutes', async () => {
    const now = Date.now();
    const list = await renderWakes([
      wake({
        state: 'running',
        started_at_ms: now - 5 * 60_000,
        heartbeat_at_ms: now - 4 * 60_000
      })
    ]);

    expect(within(list).getByText('running for 4 minutes')).toBeTruthy();
  });

  it('measures a running wake from its heartbeat rather than its start', async () => {
    const now = Date.now();
    const list = await renderWakes([
      wake({
        state: 'running',
        started_at_ms: now - 30 * 60_000,
        heartbeat_at_ms: now - 3 * 60_000
      })
    ]);

    expect(within(list).getByText('running for 3 minutes')).toBeTruthy();
    expect(within(list).queryByText('running for 30 minutes')).toBeNull();
  });

  it('shows the server sentence and labels a watchdog cancellation', async () => {
    const list = await renderWakes([
      wake({
        state: 'failed',
        error_code: 'watchdog',
        error_message: 'The run stopped heartbeating, so the watchdog cancelled it.'
      })
    ]);
    const row = within(list).getByRole('listitem');

    expect(row.getAttribute('data-wake-watchdog')).toBe('true');
    expect(within(row).getByText('Watchdog')).toBeTruthy();
    expect(
      within(row).getByText('The run stopped heartbeating, so the watchdog cancelled it.')
    ).toBeTruthy();
  });

  it('falls back to a fixed sentence when a watchdog cancellation has no message', async () => {
    const list = await renderWakes([
      wake({ state: 'failed', error_code: 'watchdog', error_message: null })
    ]);
    const row = within(list).getByRole('listitem');

    expect(within(row).getByText('Watchdog')).toBeTruthy();
    expect(
      within(row).getByText('The watchdog cancelled this wake because the run stopped responding.')
    ).toBeTruthy();
  });

  it('leaves an ordinary failure unchanged', async () => {
    const list = await renderWakes([
      wake({
        state: 'failed',
        error_code: 'run_failed',
        error_message: 'The run failed before it could start.'
      })
    ]);
    const row = within(list).getByRole('listitem');

    expect(within(row).getByText('Failed')).toBeTruthy();
    expect(within(row).getByText('The run failed before it could start.')).toBeTruthy();
    expect(within(row).queryByText('Watchdog')).toBeNull();
    expect(row.getAttribute('data-wake-watchdog')).toBeNull();
  });

  it('shows a failure code and bounds the provider detail', async () => {
    const detail = 'x'.repeat(240);
    const list = await renderWakes([
      wake({ state: 'failed', error_code: 'provider_timeout', error_message: detail })
    ]);
    const row = within(list).getByRole('listitem');

    expect(within(row).getByText('Error code: provider_timeout')).toBeTruthy();
    expect(within(row).getByText('x'.repeat(179) + '…')).toBeTruthy();
    expect(within(row).queryByText(detail)).toBeNull();
  });
});

describe('Settings bot wake ceiling and idle backoff', () => {
  it('renders the 288 default for a bot without a stored cap', () => {
    render(BotWakePanel, { props: { bot: bot() } });

    expect(screen.getByText('Wakes today 0 / 288')).toBeTruthy();
    const input = screen.getByLabelText('Daily wake ceiling for Ada') as HTMLInputElement;
    expect(input.value).toBe('288');
    // The live row value is what the panel's count uses.
    cleanup();
    render(BotWakePanel, { props: { bot: bot({ wake_cap_per_day: 48, wakes_today: 3 }) } });
    expect(screen.getByText('Wakes today 3 / 48')).toBeTruthy();
  });

  it('saves a new ceiling through PATCH and updates the row', async () => {
    const row = bot({ wake_cap_per_day: 288 });
    botsState.bots = [row];
    const updated = bot({ wake_cap_per_day: 120 });
    vi.mocked(api.patchBot).mockResolvedValue(updated);
    vi.mocked(api.bots).mockResolvedValue([updated]);
    render(BotWakePanel, { props: { bot: row } });

    const input = screen.getByLabelText('Daily wake ceiling for Ada') as HTMLInputElement;
    expect(input.value).toBe('288');
    await fireEvent.input(input, { target: { value: '120' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save daily wake ceiling for Ada' }));

    await vi.waitFor(() =>
      expect(api.patchBot).toHaveBeenCalledWith('b1', { wake_cap_per_day: 120 })
    );
    await vi.waitFor(() => expect(api.bots).toHaveBeenCalledTimes(1));
    expect(botsState.bots[0].wake_cap_per_day).toBe(120);
    expect(botsState.wakeCapErrorFor('b1')).toBe('');
  });

  it('refuses an out-of-range ceiling, restores the stored value and keeps the row', async () => {
    const row = bot({ wake_cap_per_day: 288 });
    botsState.bots = [row];
    render(BotWakePanel, { props: { bot: row } });

    const input = screen.getByLabelText('Daily wake ceiling for Ada') as HTMLInputElement;
    await fireEvent.input(input, { target: { value: '500' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save daily wake ceiling for Ada' }));

    expect(await screen.findByText(BOT_WAKE_CAP_INVALID_MESSAGE)).toBeTruthy();
    expect(api.patchBot).not.toHaveBeenCalled();
    expect(input.value).toBe('288');
    expect(botsState.bots[0].wake_cap_per_day).toBe(288);
  });

  it('explains an idle backoff at streak 1', () => {
    render(BotWakePanel, { props: { bot: bot({ idle_wake_streak: 1 }) } });

    expect(
      screen.getByText(
        'Idle backoff ×1 — the next check is delayed because recent wakes did no work.'
      )
    ).toBeTruthy();
  });

  it('hides the idle hint at streak 0', () => {
    render(BotWakePanel, { props: { bot: bot({ idle_wake_streak: 0 }) } });

    expect(screen.queryByText(/Idle backoff/)).toBeNull();
  });

  it('renders the retry failure count and next retry instant', () => {
    const nextRetry = Date.UTC(2026, 10, 30, 12, 0);
    render(
      BotWakePanel,
      { props: { bot: bot({ wake_consecutive_failures: 3, wake_paused_until_ms: nextRetry }) } }
    );

    expect(
      screen.getByText(
        'Wake retry failures: 3 · next retry ' + formatAbsoluteTimestamp(nextRetry)
      )
    ).toBeTruthy();
  });

  it('explains when the retry cap has paused the bot', () => {
    render(
      BotWakePanel,
      { props: { bot: bot({ state: 'paused', wake_consecutive_failures: 6 }) } }
    );

    expect(
      screen.getByText('Automatic wake retries paused after 6 consecutive failures.')
    ).toBeTruthy();
  });
});
