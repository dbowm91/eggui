import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, within } from '@testing-library/svelte';

vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return {
    ...actual,
    bots: vi.fn(),
    botContinuity: vi.fn(),
    botMemoryEpisodes: vi.fn(),
    botMemoryPolicy: vi.fn(),
    patchBotMemoryPolicy: vi.fn(),
    dreamBot: vi.fn(),
    patchBot: vi.fn()
  };
});

import BotMemoryPanel from './BotMemoryPanel.svelte';
import * as api from '../../api';
import { app } from '../../app-state.svelte';
import {
  BOT_OUT_OF_BUDGET_EXPLANATION,
  BOT_PAUSED_WAKE_EXPLANATION,
  botsState
} from '../../bots-state.svelte';
import { formatAbsoluteTimestamp } from '../../format';
import { toasts } from '../../toasts.svelte';
import type { BotContinuity, BotMemoryPolicy, BotRecord, BotWakeRecord } from '../../api';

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
    dream_hour: 3,
    ...overrides
  };
}

function continuity(overrides: Partial<BotContinuity> = {}): BotContinuity {
  return {
    bot_id: 'b1',
    continuity: 'First line\nSecond line',
    continuity_version: 3,
    last_dream_at_ms: 1_700_000_000_000,
    dream_hour: 3,
    summary_version: 2,
    summary_updated_at_ms: 1_700_000_100_000,
    summary_through_message_id: 'msg-0123456789abcdef',
    ...overrides
  };
}

function wake(overrides: Partial<BotWakeRecord> = {}): BotWakeRecord {
  return {
    id: 'w1',
    attempt: 0,
    retry_of: null,
    bot_id: 'b1',
    trigger: 'dream',
    reason: 'Owner requested a dream.',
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

function memoryPolicy(overrides: Partial<BotMemoryPolicy> = {}): BotMemoryPolicy {
  return {
    bot_id: 'b1',
    quota_items: 5000,
    quota_episodes: 20000,
    quota_nodes: 2000,
    quota_bytes: 52428800,
    warm_episode_days: 90,
    cold_episode_days: 365,
    updated_at_ms: 0,
    last_maintenance: null,
    ...overrides
  };
}

async function openPanel(row: BotRecord = bot()) {
  render(BotMemoryPanel, { props: { bot: row } });
  await fireEvent.click(screen.getByRole('button', { name: `Show memory for ${row.name}` }));
}

beforeEach(() => {
  vi.mocked(api.bots).mockResolvedValue([]);
  vi.mocked(api.botContinuity).mockResolvedValue(continuity());
  vi.mocked(api.botMemoryEpisodes).mockResolvedValue({ episodes: [], counts: {}, node_counts: {} });
  vi.mocked(api.botMemoryPolicy).mockResolvedValue(memoryPolicy());
  vi.mocked(api.patchBotMemoryPolicy).mockResolvedValue(memoryPolicy());
  vi.mocked(api.dreamBot).mockResolvedValue(wake());
  vi.mocked(api.patchBot).mockResolvedValue(bot({ dream_hour: 5 }));
  botsState.bots = [];
  botsState.loading = false;
  botsState.error = '';
  botsState.actionBusy = '';
  botsState.wakeHistory = {};
  botsState.wakeHistoryLoading = {};
  botsState.wakeHistoryError = {};
  botsState.continuityByBot = {};
  botsState.continuityLoading = {};
  botsState.continuityError = {};
  botsState.dreamHourError = {};
  toasts.clear();
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  toasts.clear();
  botsState.bots = [];
  botsState.wakeHistory = {};
  botsState.wakeHistoryLoading = {};
  botsState.wakeHistoryError = {};
  botsState.continuityByBot = {};
  botsState.continuityLoading = {};
  botsState.continuityError = {};
  botsState.dreamHourError = {};
});

describe('Settings bot memory panel', () => {
  it('stays collapsed until opened, then loads continuity lazily', async () => {
    render(BotMemoryPanel, { props: { bot: bot() } });

    expect(screen.getByRole('region', { name: 'Memory for Ada' })).toBeTruthy();
    expect(api.botContinuity).not.toHaveBeenCalled();

    await fireEvent.click(screen.getByRole('button', { name: 'Show memory for Ada' }));

    await vi.waitFor(() => expect(api.botContinuity).toHaveBeenCalledWith('b1'));
    expect(await screen.findByRole('region', { name: 'Continuity note' })).toBeTruthy();
  });

  it('renders the note with its line breaks, version and last-dreamed local time', async () => {
    await openPanel();

    const region = await screen.findByRole('region', { name: 'Continuity note' });
    const note = await screen.findByText(/First line/);
    // The line break survives in the rendered note; the pre-wrap block keeps it
    // visible without turning the note into markup.
    expect(note.textContent).toBe('First line\nSecond line');
    expect(note.classList.contains('bot-memory-note-text')).toBe(true);
    expect(within(region).getByText(/v3/)).toBeTruthy();
    expect(region.textContent).toContain(
      `Last dreamed ${formatAbsoluteTimestamp(continuity().last_dream_at_ms as number)}`
    );
  });

  it('keeps the previous note behind a disclosure and counts refused rewrites', async () => {
    vi.mocked(api.botContinuity).mockResolvedValue(
      continuity({
        previous_continuity: 'Older goals and open loops',
        previous_continuity_at_ms: 1_700_000_200_000,
        continuity_refusals: 2
      })
    );
    await openPanel();

    const region = await screen.findByRole('region', { name: 'Continuity note' });
    // The current note still renders in full.
    expect(await screen.findByText(/First line/)).toBeTruthy();
    const previous = region.querySelector('.bot-memory-previous') as HTMLDetailsElement;
    expect(previous).toBeTruthy();
    expect(previous.open).toBe(false);
    expect(previous.querySelector('summary')?.textContent).toContain('Previous note');
    expect(previous.querySelector('summary')?.textContent).toContain(
      formatAbsoluteTimestamp(1_700_000_200_000)
    );
    expect(previous.querySelector('p.bot-memory-note-text')?.textContent).toBe(
      'Older goals and open loops'
    );
    // The source wraps the sentence across lines; compare on one line.
    expect(
      previous.querySelector('p.hint')?.textContent?.replace(/\s+/g, ' ')
    ).toContain('no restore action yet');
    expect(region.textContent).toContain(
      '2 rewrites refused by the shrink guard. The current note is unchanged.'
    );
  });

  it('hides the previous note and the refusal count when there is nothing to show', async () => {
    await openPanel();

    const region = await screen.findByRole('region', { name: 'Continuity note' });
    expect(region.querySelector('.bot-memory-previous')).toBeNull();
    expect(region.textContent).not.toContain('refused by the shrink guard');
  });

  it('states when there is no continuity note yet', async () => {
    vi.mocked(api.botContinuity).mockResolvedValue(
      continuity({ continuity: null, continuity_version: 0, last_dream_at_ms: null })
    );
    await openPanel();

    expect(await screen.findByText('No continuity note yet. A dream writes one.')).toBeTruthy();
    const region = screen.getByRole('region', { name: 'Continuity note' });
    expect(region.textContent).toContain('v0');
    expect(region.textContent).toContain('Never dreamed');
  });

  it('shows summary diagnostics as internal context, not as a message', async () => {
    await openPanel();

    const panel = screen.getByRole('region', { name: 'Memory for Ada' });
    expect(
      await within(panel).findByText(
        `Summary v2 · updated ${formatAbsoluteTimestamp(1_700_000_100_000)} · through message msg-0123`
      )
    ).toBeTruthy();
    expect(panel.textContent).toContain('internal context');
    expect(panel.textContent).toContain('not a message in this conversation');
  });

  it('shows No summary yet for a bot without a rolling summary', async () => {
    vi.mocked(api.botContinuity).mockResolvedValue(
      continuity({ summary_version: 0, summary_updated_at_ms: null, summary_through_message_id: null })
    );
    await openPanel();

    expect(await screen.findByText(/No summary yet/)).toBeTruthy();
  });

  it('disables Dream now for a paused bot and exposes the reason as text', async () => {
    await openPanel(bot({ state: 'paused' }));

    const dreamNow = screen.getByRole('button', { name: 'Dream now for Ada' }) as HTMLButtonElement;
    expect(dreamNow.disabled).toBe(true);
    expect(dreamNow.title).toContain(BOT_PAUSED_WAKE_EXPLANATION);
    expect(screen.getByText(BOT_PAUSED_WAKE_EXPLANATION)).toBeTruthy();

    await fireEvent.click(dreamNow);
    expect(api.dreamBot).not.toHaveBeenCalled();
  });

  it('disables Dream now out of budget with the shared recovery explanation', async () => {
    await openPanel(bot({ remaining_today: 0, budget_paused: true }));

    const dreamNow = screen.getByRole('button', { name: 'Dream now for Ada' }) as HTMLButtonElement;
    expect(dreamNow.disabled).toBe(true);
    expect(screen.getByText(BOT_OUT_OF_BUDGET_EXPLANATION)).toBeTruthy();
  });

  it('shows episodes and filters them by retention class', async () => {
    vi.mocked(api.botMemoryEpisodes).mockResolvedValue({
      episodes: [
        {
          id: 'e1', title: 'Wake: nightly build', summary: 'Wake completed.',
          source: 'wake', retention_class: 'warm', started_at_ms: 1, ended_at_ms: 2
        }
      ],
      counts: { warm: 1 },
      node_counts: { warm: 1 }
    });
    await openPanel();

    expect(await screen.findByText('Wake: nightly build')).toBeTruthy();
    const panel = screen.getByRole('region', { name: 'Memory for Ada' });
    expect(panel.textContent).toContain('1 warm');
    await fireEvent.change(screen.getByLabelText('Episode class'), { target: { value: 'cold' } });
    await vi.waitFor(() => expect(api.botMemoryEpisodes).toHaveBeenCalledWith('b1', 'cold'));
  });

  it('renders the empty last-maintenance state', async () => {
    await openPanel();

    expect(await screen.findByText('No maintenance pass yet.')).toBeTruthy();
  });

  it('saves quota edits and displays the returned values', async () => {
    vi.mocked(api.patchBotMemoryPolicy).mockResolvedValue(memoryPolicy({ quota_items: 6000 }));
    await openPanel();

    const input = screen.getByLabelText('Item quota for Ada') as HTMLInputElement;
    expect(input.value).toBe('5000');
    await fireEvent.input(input, { target: { value: '6000' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save memory quota settings for Ada' }));

    await vi.waitFor(() =>
      expect(api.patchBotMemoryPolicy).toHaveBeenCalledWith('b1', {
        quota_items: 6000,
        quota_episodes: 20000,
        quota_nodes: 2000,
        quota_bytes: 52428800,
        warm_episode_days: 90,
        cold_episode_days: 365
      })
    );
    expect(input.value).toBe('6000');
    expect(screen.getByText(/Quotas:/).textContent).toContain('6000 items');
  });

  it('restores saved quotas when the server refuses a policy edit', async () => {
    vi.mocked(api.patchBotMemoryPolicy).mockRejectedValue(
      new Error('The memory policy could not be stored.')
    );
    await openPanel();

    const input = screen.getByLabelText('Item quota for Ada') as HTMLInputElement;
    await fireEvent.input(input, { target: { value: '6000' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save memory quota settings for Ada' }));

    expect(await screen.findByText('The memory policy could not be stored.')).toBeTruthy();
    expect(input.value).toBe('5000');
  });

  it('requests a dream and refreshes the row and the continuity payload', async () => {
    await openPanel();
    await vi.waitFor(() => expect(botsState.continuity('b1')).not.toBeNull());
    vi.mocked(api.botContinuity).mockClear();
    vi.mocked(api.bots).mockClear();

    await fireEvent.click(screen.getByRole('button', { name: 'Dream now for Ada' }));

    await vi.waitFor(() => expect(api.dreamBot).toHaveBeenCalledWith('b1'));
    await vi.waitFor(() => expect(api.bots).toHaveBeenCalledTimes(1));
    await vi.waitFor(() => expect(api.botContinuity).toHaveBeenCalledTimes(1));
    expect(toasts.items.some(item => item.message === 'Dream requested')).toBe(true);
  });

  it('saves the local dream hour through PATCH', async () => {
    await openPanel();

    const input = screen.getByLabelText('Dream hour (local time) for Ada') as HTMLInputElement;
    expect(input.value).toBe('3');
    await fireEvent.input(input, { target: { value: '5' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save dream hour for Ada' }));

    await vi.waitFor(() => expect(api.patchBot).toHaveBeenCalledWith('b1', { dream_hour: 5 }));
    await vi.waitFor(() => expect(api.bots).toHaveBeenCalledTimes(1));
  });

  it('shows the server sentence for an invalid dream hour and restores the stored value', async () => {
    vi.mocked(api.patchBot).mockRejectedValue(
      new Error('The dream hour must be an integer between 0 and 23.')
    );
    await openPanel();

    const input = screen.getByLabelText('Dream hour (local time) for Ada') as HTMLInputElement;
    await fireEvent.input(input, { target: { value: '25' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save dream hour for Ada' }));

    expect(
      await screen.findByText('The dream hour must be an integer between 0 and 23.')
    ).toBeTruthy();
    expect(input.value).toBe('3');
  });

  it('refreshes a loaded panel when the workspace change signal fires', async () => {
    await openPanel();
    await vi.waitFor(() => expect(api.botContinuity).toHaveBeenCalledTimes(1));
    await vi.waitFor(() => expect(botsState.continuity('b1')).not.toBeNull());

    botsState.onWorkspaceChanged('bots');

    await vi.waitFor(() => expect(api.botContinuity).toHaveBeenCalledTimes(2));
    expect(screen.getByRole('button', { name: 'Dream now for Ada' })).toBeTruthy();
  });

  it('links to the same composed-context preview the bot chat shows', async () => {
    const openContext = vi.spyOn(app, 'openBotContext').mockImplementation(() => {});
    await openPanel();

    await fireEvent.click(screen.getByRole('button', { name: 'Open context for Ada' }));
    expect(openContext).toHaveBeenCalledWith('conv-b1');
  });
});
