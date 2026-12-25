import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('./api', async importOriginal => {
  const actual = await importOriginal<typeof import('./api')>();
  return {
    ...actual,
    bots: vi.fn(),
    botContinuity: vi.fn(),
    botContextPreview: vi.fn(),
    botWakes: vi.fn(),
    createBot: vi.fn(),
    dreamBot: vi.fn(),
    patchBot: vi.fn(),
    tempIncreaseBot: vi.fn(),
    pauseBot: vi.fn(),
    resumeBot: vi.fn(),
    retireBot: vi.fn(),
    reenlistBot: vi.fn(),
    deleteBot: vi.fn(),
    wakeBot: vi.fn()
  };
});

import * as api from './api';
import {
  BOT_OUT_OF_BUDGET_EXPLANATION,
  BOT_PAUSED_WAKE_EXPLANATION,
  BOT_RETIRED_WAKE_EXPLANATION,
  BOT_WAKE_CAP_INVALID_MESSAGE,
  botDailyBudgetDefault,
  botDreamHour,
  botDreamHourDefault,
  botForConversation,
  botIdleWakeStreak,
  botIsWorking,
  botLimit,
  botModelBinding,
  botWakeCap,
  botWakesToday,
  botsState,
  canDream,
  canStartBot,
  canWake,
  dreamBlockedExplanation,
  formatTokenCount,
  messageIdPrefix,
  outOfBudget,
  wakeBlockedExplanation
} from './bots-state.svelte';
import { toasts } from './toasts.svelte';
import type { BotContinuity, BotContextPreview, BotRecord, BotWakeRecord } from './api';

function bot(overrides: Partial<BotRecord> = {}): BotRecord {
  return {
    id: 'b1',
    name: 'Ada',
    icon: 'sparkles',
    color: 'slate',
    conversation_id: 'conv-b1',
    folder_id: 'folder-b1',
    owner_context_enabled: true,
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

function continuity(overrides: Partial<BotContinuity> = {}): BotContinuity {
  return {
    bot_id: 'b1',
    continuity: 'Keep the garden notes short.\nAsk before deleting anything.',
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

function preview(overrides: Partial<BotContextPreview> = {}): BotContextPreview {
  return {
    bot_id: 'b1',
    context_profile: 'chat',
    total_bytes: 20_480,
    budget_bytes: 98_304,
    sections: [
      { section: 'summary', bytes: 2_048, cap_bytes: 8_192, truncated: false, detail: 'Summary.' },
      { section: 'tail', bytes: 8_192, cap_bytes: 65_536, truncated: true, detail: 'Tail cut.' },
      { section: 'continuity', bytes: 1_024, cap_bytes: 8_192, truncated: false, detail: 'Note.' },
      { section: 'bot_memory', bytes: 2_560, cap_bytes: 10_240, truncated: false, detail: 'One bot item.' },
      { section: 'owner_context', bytes: 512, cap_bytes: 2_048, truncated: false, detail: 'One owner item.' }
    ],
    summary_version: 2,
    continuity_version: 3,
    memory_items: [{ id: 'm1', title: 'Keep notes short', kind: 'preference', channel: 'bot' }],
    tail_messages: 80,
    ...overrides
  };
}

beforeEach(() => {
  vi.mocked(api.bots).mockResolvedValue([]);
  vi.mocked(api.botContinuity).mockResolvedValue(continuity());
  vi.mocked(api.botContextPreview).mockResolvedValue(preview());
  vi.mocked(api.botWakes).mockResolvedValue([]);
  vi.mocked(api.dreamBot).mockResolvedValue(wake({ trigger: 'dream' }));
  vi.mocked(api.createBot).mockResolvedValue(bot());
  vi.mocked(api.patchBot).mockResolvedValue(bot());
  vi.mocked(api.tempIncreaseBot).mockResolvedValue(bot());
  vi.mocked(api.pauseBot).mockResolvedValue(bot({ state: 'paused' }));
  vi.mocked(api.resumeBot).mockResolvedValue(bot());
  vi.mocked(api.retireBot).mockResolvedValue(bot({ state: 'retired', retired_at_ms: 2 }));
  vi.mocked(api.reenlistBot).mockResolvedValue(bot());
  vi.mocked(api.deleteBot).mockResolvedValue(undefined);
  vi.mocked(api.wakeBot).mockResolvedValue(wake());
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
  botsState.contextPreviewByBot = {};
  botsState.contextPreviewLoading = {};
  botsState.contextPreviewError = {};
  botsState.modelError = {};
  botsState.wakeCapError = {};
  toasts.clear();
  window.location.hash = '';
});

afterEach(() => {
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
  botsState.contextPreviewByBot = {};
  botsState.contextPreviewLoading = {};
  botsState.contextPreviewError = {};
  botsState.modelError = {};
  botsState.wakeCapError = {};
  window.location.hash = '';
});

describe('bot list state', () => {
  it('loads every bot and splits non-retired rows from retired ones', async () => {
    vi.mocked(api.bots).mockResolvedValue([
      bot({ id: 'active', unread_count: 3 }),
      bot({ id: 'paused', state: 'paused' }),
      bot({ id: 'retired', state: 'retired', retired_at_ms: 9, unread_count: 2 })
    ]);

    await botsState.load();

    expect(api.bots).toHaveBeenCalledTimes(1);
    expect(botsState.loading).toBe(false);
    expect(botsState.error).toBe('');
    expect(botsState.bots.map(row => row.id)).toEqual(['active', 'paused', 'retired']);
    expect(botsState.activeBots.map(row => row.id)).toEqual(['active', 'paused']);
    expect(botsState.retiredBots.map(row => row.id)).toEqual(['retired']);
    // Unread counts travel with the row for the sidebar dot.
    expect(botsState.activeBots[0].unread_count).toBe(3);
    expect(botsState.retiredBots[0].unread_count).toBe(2);
  });

  it('refuses a fourth non-retired bot at the ADR cap', () => {
    botsState.bots = [
      bot({ id: 'a' }),
      bot({ id: 'b' }),
      bot({ id: 'c', state: 'paused' })
    ];
    expect(botLimit).toBe(3);
    expect(botsState.canCreate).toBe(false);
  });

  it('refreshes on the workspace change signal', async () => {
    await botsState.load();
    botsState.onWorkspaceChanged('bots');
    await vi.waitFor(() => expect(api.bots).toHaveBeenCalledTimes(2));
  });
});

describe('bot creation and rename', () => {
  it('creates a bot, refreshes the list and opens its conversation for onboarding', async () => {
    const created = bot({ id: 'new', name: 'Scout', conversation_id: 'conv-new', onboarding: 'pending' });
    vi.mocked(api.createBot).mockResolvedValue(created);
    vi.mocked(api.bots).mockResolvedValue([created]);

    const result = await botsState.create('Scout');

    expect(api.createBot).toHaveBeenCalledWith('Scout');
    expect(api.bots).toHaveBeenCalledTimes(1);
    expect(result?.id).toBe('new');
    expect(botsState.bots).toEqual([created]);
    expect(window.location.hash).toBe('#/chat/conv-new');
    expect(botsState.actionBusy).toBe('');
  });

  it('surfaces a create refusal as a toast without navigating', async () => {
    vi.mocked(api.createBot).mockRejectedValue(
      new api.ApiRequestError(409, 'bot_limit_reached', 'Three bots already exist.')
    );
    const error = vi.spyOn(toasts, 'error');

    const result = await botsState.create();

    expect(result).toBeNull();
    expect(error).toHaveBeenCalledWith('Three bots already exist.');
    expect(window.location.hash).toBe('');
    expect(botsState.bots).toEqual([]);
    expect(botsState.actionBusy).toBe('');
  });

  it('renames a bot and reloads the row', async () => {
    const row = bot();
    botsState.bots = [row];
    vi.mocked(api.patchBot).mockResolvedValue({ ...row, name: 'Grace' });
    vi.mocked(api.bots).mockResolvedValue([{ ...row, name: 'Grace' }]);

    expect(await botsState.rename('b1', '  Grace  ')).toBe(true);

    expect(api.patchBot).toHaveBeenCalledWith('b1', { name: 'Grace' });
    expect(botsState.bots[0].name).toBe('Grace');
  });

  it('explains a blank rename without calling the route', async () => {
    const error = vi.spyOn(toasts, 'error');
    expect(await botsState.rename('b1', '   ')).toBe(false);
    expect(api.patchBot).not.toHaveBeenCalled();
    expect(error).toHaveBeenCalledWith('A bot name cannot be empty.');
  });
});

describe('bot lifecycle actions', () => {
  it('pauses, resumes, retires, re-enlists and deletes through their routes', async () => {
    const row = bot();
    botsState.bots = [row];
    vi.mocked(api.bots).mockResolvedValue([row]);

    expect(await botsState.pause('b1')).toBe(true);
    expect(api.pauseBot).toHaveBeenCalledWith('b1');

    expect(await botsState.resume('b1')).toBe(true);
    expect(api.resumeBot).toHaveBeenCalledWith('b1');

    expect(await botsState.retire('b1')).toBe(true);
    expect(api.retireBot).toHaveBeenCalledWith('b1');

    expect(await botsState.reenlist('b1')).toBe(true);
    expect(api.reenlistBot).toHaveBeenCalledWith('b1');

    expect(await botsState.deleteBot('b1')).toBe(true);
    expect(api.deleteBot).toHaveBeenCalledWith('b1');

    // Every successful action refetches the durable list.
    expect(api.bots).toHaveBeenCalledTimes(5);
    expect(botsState.actionBusy).toBe('');
  });

  it('toasts a refusal and leaves the list untouched', async () => {
    const row = bot();
    botsState.bots = [row];
    vi.mocked(api.pauseBot).mockRejectedValue(
      new api.ApiRequestError(409, 'bot_not_active', 'This bot cannot be paused.')
    );
    const error = vi.spyOn(toasts, 'error');

    expect(await botsState.pause('b1')).toBe(false);

    expect(error).toHaveBeenCalledWith('This bot cannot be paused.');
    expect(botsState.bots).toEqual([row]);
    expect(api.bots).not.toHaveBeenCalled();
    expect(botsState.actionBusy).toBe('');
  });

  it('serializes actions so a second bot cannot start while one is busy', async () => {
    vi.mocked(api.pauseBot).mockClear();
    vi.mocked(api.createBot).mockClear();
    let finishPause: (value: BotRecord) => void = () => {};
    vi.mocked(api.pauseBot).mockReturnValueOnce(
      new Promise<BotRecord>(resolve => { finishPause = resolve; })
    );
    const row = bot();
    botsState.bots = [row, bot({ id: 'b2', name: 'Bea' })];
    vi.mocked(api.bots).mockResolvedValue([bot({ state: 'paused' }), bot({ id: 'b2', name: 'Bea' })]);

    const first = botsState.pause('b1');
    expect(botsState.actionBusy).toBe('b1');

    await expect(botsState.pause('b2')).resolves.toBe(false);
    await expect(botsState.create('Other')).resolves.toBeNull();
    expect(api.pauseBot).toHaveBeenCalledTimes(1);
    expect(api.pauseBot).toHaveBeenCalledWith('b1');
    expect(api.createBot).not.toHaveBeenCalled();
    expect(botsState.actionBusy).toBe('b1');

    finishPause(row);
    await expect(first).resolves.toBe(true);
    expect(botsState.actionBusy).toBe('');
  });
});

describe('bot token budget', () => {
  it('formats tokens as integers with thousands separators, never currency', () => {
    expect(botDailyBudgetDefault).toBe(1_000_000_000);
    expect(formatTokenCount(1_234_567)).toBe('1,234,567');
    expect(formatTokenCount(500_000_000)).toBe('500,000,000');
    expect(formatTokenCount(undefined)).toBe('0');
  });

  it('derives out-of-budget from budget_paused or a zero remaining allowance', () => {
    expect(outOfBudget(bot({ remaining_today: 0 }))).toBe(true);
    expect(outOfBudget(bot({ remaining_today: 7 }))).toBe(false);
    expect(outOfBudget(bot({ budget_paused: true, remaining_today: 7 }))).toBe(true);
    expect(outOfBudget(bot({ budget_paused: false, remaining_today: 0 }))).toBe(true);
  });

  it('refuses Start at a zero allowance or a budget pause, and allows it otherwise', () => {
    expect(canStartBot(bot({ remaining_today: 0 }))).toBe(false);
    expect(canStartBot(bot({ budget_paused: true }))).toBe(false);
    expect(canStartBot(bot({ remaining_today: 1, budget_paused: false }))).toBe(true);
    expect(canStartBot(bot({ state: 'retired' }))).toBe(false);
    expect(BOT_OUT_OF_BUDGET_EXPLANATION).toMatch(/temporary increase/i);
  });

  it('lists the rows whose allowance is spent', () => {
    botsState.bots = [
      bot({ id: 'ok', remaining_today: 10 }),
      bot({ id: 'spent', remaining_today: 0 }),
      bot({ id: 'system', budget_paused: true }),
      bot({ id: 'retired', state: 'retired', remaining_today: 0 })
    ];

    expect(botsState.outOfBudgetBots.map(row => row.id)).toEqual(['spent', 'system']);
    expect(botsState.isOutOfBudget(botsState.bots[1])).toBe(true);
    expect(botsState.canStart(botsState.bots[1])).toBe(false);
  });

  it('saves a daily budget through PATCH and refreshes the row', async () => {
    const row = bot();
    botsState.bots = [row];
    const updated = bot({
      daily_token_budget: 750_000_000,
      allowance_today: 750_000_000,
      remaining_today: 750_000_000
    });
    vi.mocked(api.patchBot).mockResolvedValue(updated);
    vi.mocked(api.bots).mockResolvedValue([updated]);
    const success = vi.spyOn(toasts, 'success');

    expect(await botsState.setDailyBudget('b1', 750_000_000)).toBe(true);

    expect(api.patchBot).toHaveBeenCalledWith('b1', { daily_token_budget: 750_000_000 });
    expect(api.bots).toHaveBeenCalledTimes(1);
    expect(botsState.bots[0].daily_token_budget).toBe(750_000_000);
    expect(success).toHaveBeenCalledWith('Daily budget saved.');
    expect(botsState.actionBusy).toBe('');
  });

  it('surfaces a server invalid_budget rejection and keeps the previous value', async () => {
    const row = bot();
    botsState.bots = [row];
    const message = 'The daily budget must be between 0 and 10000000000 tokens.';
    vi.mocked(api.patchBot).mockRejectedValue(new api.ApiRequestError(400, 'invalid_budget', message));
    const error = vi.spyOn(toasts, 'error');

    expect(await botsState.setDailyBudget('b1', 999)).toBe(false);

    expect(api.patchBot).toHaveBeenCalledWith('b1', { daily_token_budget: 999 });
    expect(error).toHaveBeenCalledWith(message);
    expect(api.bots).not.toHaveBeenCalled();
    expect(botsState.bots[0].daily_token_budget).toBe(500_000_000);
  });

  it('applies a temporary increase and refreshes the row back to active work', async () => {
    const until = Date.now() + 3_600_000;
    const paused = bot({ remaining_today: 0, budget_paused: true });
    botsState.bots = [paused];
    const updated = bot({
      temp_budget_extra: 2_000_000,
      temp_budget_until_ms: until,
      allowance_today: 502_000_000,
      remaining_today: 502_000_000,
      budget_paused: false
    });
    vi.mocked(api.tempIncreaseBot).mockResolvedValue(updated);
    vi.mocked(api.bots).mockResolvedValue([updated]);

    expect(await botsState.tempIncrease('b1', 2_000_000)).toBe(true);

    expect(api.tempIncreaseBot).toHaveBeenCalledWith('b1', 2_000_000);
    expect(api.bots).toHaveBeenCalledTimes(1);
    expect(botsState.bots[0].temp_budget_extra).toBe(2_000_000);
    expect(botsState.bots[0].temp_budget_until_ms).toBe(until);
    expect(outOfBudget(botsState.bots[0])).toBe(false);
  });

  it('surfaces a temporary-increase refusal and leaves the row unchanged', async () => {
    const row = bot({ remaining_today: 0, budget_paused: true });
    botsState.bots = [row];
    const message = 'The temporary increase must be between 0 and 10000000000 tokens.';
    vi.mocked(api.tempIncreaseBot).mockRejectedValue(
      new api.ApiRequestError(400, 'invalid_budget', message)
    );
    const error = vi.spyOn(toasts, 'error');

    expect(await botsState.tempIncrease('b1', 0)).toBe(false);

    // The server owns the range check, so its sentence is what the owner sees.
    expect(api.tempIncreaseBot).toHaveBeenCalledWith('b1', 0);
    expect(error).toHaveBeenCalledWith(message);
    expect(botsState.bots).toEqual([row]);
  });
});

describe('bot wakes', () => {
  it('requests a wake, toasts, and refreshes the row and a loaded history', async () => {
    const row = bot();
    botsState.bots = [row];
    vi.mocked(api.bots).mockResolvedValue([row]);
    vi.mocked(api.botWakes).mockResolvedValue([wake()]);
    await botsState.loadWakes('b1');
    const success = vi.spyOn(toasts, 'success');

    expect(await botsState.wakeBot('b1', 'Check the inbox')).toBe(true);

    expect(api.wakeBot).toHaveBeenCalledWith('b1', 'Check the inbox');
    expect(success).toHaveBeenCalledWith('Wake requested');
    // The durable row is refetched, and an already-open history panel refreshes.
    expect(api.bots).toHaveBeenCalledTimes(1);
    expect(api.botWakes).toHaveBeenCalledTimes(2);
    expect(botsState.actionBusy).toBe('');
  });

  it('wakes without a reason and refreshes only the bot list', async () => {
    const row = bot();
    botsState.bots = [row];
    vi.mocked(api.bots).mockResolvedValue([row]);

    expect(await botsState.wakeBot('b1')).toBe(true);

    expect(api.wakeBot).toHaveBeenCalledWith('b1', undefined);
    expect(api.bots).toHaveBeenCalledTimes(1);
    // A panel that never opened is not fetched.
    expect(api.botWakes).not.toHaveBeenCalled();
  });

  it('surfaces the daily wake limit and leaves the row and history intact', async () => {
    const row = bot();
    const rows = [wake({ id: 'w-old' })];
    botsState.bots = [row];
    vi.mocked(api.botWakes).mockResolvedValue(rows);
    await botsState.loadWakes('b1');
    const message = 'This bot has reached its daily wake limit of 48.';
    vi.mocked(api.wakeBot).mockRejectedValue(
      new api.ApiRequestError(409, 'bot_wake_limit', message)
    );
    const error = vi.spyOn(toasts, 'error');

    expect(await botsState.wakeBot('b1')).toBe(false);

    expect(error).toHaveBeenCalledWith(message);
    expect(api.bots).not.toHaveBeenCalled();
    expect(botsState.bots).toEqual([row]);
    expect(botsState.wakesFor('b1')).toEqual(rows);
    expect(botsState.wakesError('b1')).toBe('');
    expect(botsState.actionBusy).toBe('');
  });

  it('surfaces a budget refusal as the server sentence', async () => {
    const row = bot({ remaining_today: 0 });
    botsState.bots = [row];
    const message = 'This bot is out of budget for today.';
    vi.mocked(api.wakeBot).mockRejectedValue(
      new api.ApiRequestError(409, 'bot_budget_exhausted', message)
    );
    const error = vi.spyOn(toasts, 'error');

    expect(await botsState.wakeBot('b1')).toBe(false);

    expect(error).toHaveBeenCalledWith(message);
    expect(botsState.bots).toEqual([row]);
    expect(api.bots).not.toHaveBeenCalled();
  });

  it('refuses Wake now for paused, retired and out-of-budget bots', () => {
    expect(canWake(bot())).toBe(true);
    expect(canWake(bot({ state: 'paused' }))).toBe(false);
    expect(canWake(bot({ state: 'retired' }))).toBe(false);
    expect(canWake(bot({ remaining_today: 0 }))).toBe(false);
    expect(canWake(bot({ budget_paused: true }))).toBe(false);

    expect(wakeBlockedExplanation(bot())).toBe('');
    expect(wakeBlockedExplanation(bot({ state: 'paused' }))).toBe(BOT_PAUSED_WAKE_EXPLANATION);
    expect(wakeBlockedExplanation(bot({ state: 'retired' }))).toBe(BOT_RETIRED_WAKE_EXPLANATION);
    expect(wakeBlockedExplanation(bot({ remaining_today: 0 }))).toBe(
      BOT_OUT_OF_BUDGET_EXPLANATION
    );
    // A paused bot with no budget must explain the budget: Start is disabled, so
    // "start it first" would be advice the owner cannot act on.
    expect(wakeBlockedExplanation(bot({ state: 'paused', remaining_today: 0 }))).toBe(
      BOT_OUT_OF_BUDGET_EXPLANATION
    );
  });

  it('shows the working indicator only for a live wake with budget left', () => {
    expect(botIsWorking(bot({ wake_running: true }))).toBe(true);
    expect(botIsWorking(bot({ wake_running: false }))).toBe(false);
    expect(botIsWorking(bot())).toBe(false);
    // A spent allowance is the state the owner must see.
    expect(botIsWorking(bot({ wake_running: true, remaining_today: 0 }))).toBe(false);
    expect(botIsWorking(bot({ wake_running: true, budget_paused: true }))).toBe(false);
  });

  it('reads the wake cap, today’s count and the idle streak with defaults', () => {
    expect(botWakeCap(bot())).toBe(288);
    expect(botWakeCap(bot({ wake_cap_per_day: 12 }))).toBe(12);
    expect(botWakesToday(bot())).toBe(0);
    expect(botWakesToday(bot({ wakes_today: 3 }))).toBe(3);
    expect(botIdleWakeStreak(bot())).toBe(0);
    expect(botIdleWakeStreak(bot({ idle_wake_streak: 2 }))).toBe(2);
    // The cap is a small count, not a token quantity.
    expect(formatTokenCount(botWakesToday(bot({ wakes_today: 3 })))).toBe('3');
  });

  it('saves the wake ceiling through PATCH and refreshes the row', async () => {
    botsState.bots = [bot({ wake_cap_per_day: 288 })];
    const updated = bot({ wake_cap_per_day: 120 });
    vi.mocked(api.patchBot).mockResolvedValue(updated);
    vi.mocked(api.bots).mockResolvedValue([updated]);

    expect(await botsState.setWakeCap('b1', 120)).toBe(true);

    expect(api.patchBot).toHaveBeenCalledWith('b1', { wake_cap_per_day: 120 });
    expect(api.bots).toHaveBeenCalledTimes(1);
    expect(botsState.bots[0].wake_cap_per_day).toBe(120);
    expect(botsState.wakeCapErrorFor('b1')).toBe('');
    expect(toasts.items.some(item => item.message === 'Daily wake ceiling saved.')).toBe(true);
    expect(botsState.actionBusy).toBe('');
  });

  it('refuses a wake ceiling outside 1..288 without a request and keeps the row', async () => {
    botsState.bots = [bot({ wake_cap_per_day: 288 })];
    vi.mocked(api.patchBot).mockClear();

    expect(await botsState.setWakeCap('b1', 500)).toBe(false);
    expect(await botsState.setWakeCap('b1', 0)).toBe(false);
    expect(await botsState.setWakeCap('b1', 2.5)).toBe(false);

    expect(api.patchBot).not.toHaveBeenCalled();
    expect(api.bots).not.toHaveBeenCalled();
    expect(botsState.bots[0].wake_cap_per_day).toBe(288);
    expect(botsState.wakeCapErrorFor('b1')).toBe(BOT_WAKE_CAP_INVALID_MESSAGE);
    expect(botsState.actionBusy).toBe('');
  });

  it('surfaces the server invalid_wake_cap sentence and keeps the previous cap', async () => {
    botsState.bots = [bot({ wake_cap_per_day: 288 })];
    const message = 'The daily wake ceiling must be a whole number between 1 and 288.';
    vi.mocked(api.patchBot).mockRejectedValue(
      new api.ApiRequestError(400, 'invalid_wake_cap', message)
    );
    const error = vi.spyOn(toasts, 'error');

    expect(await botsState.setWakeCap('b1', 40)).toBe(false);

    expect(api.patchBot).toHaveBeenCalledWith('b1', { wake_cap_per_day: 40 });
    expect(error).toHaveBeenCalledWith(message);
    expect(api.bots).not.toHaveBeenCalled();
    expect(botsState.bots[0].wake_cap_per_day).toBe(288);
    expect(botsState.wakeCapErrorFor('b1')).toBe(message);
    expect(botsState.actionBusy).toBe('');
  });

  it('loads recent wakes newest first and reports its loading state', async () => {
    vi.mocked(api.botWakes).mockResolvedValue([
      wake({ id: 'old', created_at_ms: 100 }),
      wake({ id: 'new', created_at_ms: 300 }),
      wake({ id: 'mid', created_at_ms: 200 })
    ]);

    const pending = botsState.loadWakes('b1');
    expect(api.botWakes).toHaveBeenCalledWith('b1', 10);
    expect(botsState.wakesLoading('b1')).toBe(true);

    await pending;

    expect(botsState.wakesFor('b1').map(row => row.id)).toEqual(['new', 'mid', 'old']);
    expect(botsState.wakesLoading('b1')).toBe(false);
    expect(botsState.wakesError('b1')).toBe('');
  });

  it('keeps the previous history when a refresh fails', async () => {
    vi.mocked(api.botWakes).mockResolvedValue([wake({ id: 'kept' })]);
    await botsState.loadWakes('b1');
    vi.mocked(api.botWakes).mockRejectedValue(new Error('Wake history is unavailable.'));

    await botsState.loadWakes('b1');

    expect(botsState.wakesFor('b1').map(row => row.id)).toEqual(['kept']);
    expect(botsState.wakesError('b1')).toBe('Wake history is unavailable.');
    expect(botsState.wakesLoading('b1')).toBe(false);
  });

  it('refreshes loaded wake panels on the workspace change signal', async () => {
    vi.mocked(api.botWakes).mockResolvedValue([wake()]);
    await botsState.loadWakes('b1');
    expect(api.botWakes).toHaveBeenCalledTimes(1);

    botsState.onWorkspaceChanged('bots');

    await vi.waitFor(() => expect(api.botWakes).toHaveBeenCalledTimes(2));
  });

  it('never fetches wake history for a panel that has not opened', async () => {
    await botsState.load();

    botsState.onWorkspaceChanged('bots');

    await vi.waitFor(() => expect(api.bots).toHaveBeenCalledTimes(2));
    expect(api.botWakes).not.toHaveBeenCalled();
  });
});

describe('bot memory and dreaming', () => {
  it('loads continuity into per-bot state and reports its loading state', async () => {
    vi.mocked(api.botContinuity).mockResolvedValue(continuity());
    const loading = botsState.loadContinuity('b1');
    expect(botsState.continuityIsLoading('b1')).toBe(true);

    await loading;

    expect(api.botContinuity).toHaveBeenCalledWith('b1');
    expect(botsState.continuity('b1')).toEqual(continuity());
    expect(botsState.continuityIsLoading('b1')).toBe(false);
    expect(botsState.continuityErrorFor('b1')).toBe('');
  });

  it('keeps the previous continuity payload when a refresh fails', async () => {
    await botsState.loadContinuity('b1');
    vi.mocked(api.botContinuity).mockRejectedValueOnce(new Error('Continuity is unavailable.'));

    await botsState.loadContinuity('b1');

    expect(botsState.continuity('b1')?.continuity_version).toBe(3);
    expect(botsState.continuityErrorFor('b1')).toBe('Continuity is unavailable.');
  });

  it('requests a dream, toasts, and refreshes the row and the loaded continuity', async () => {
    await botsState.loadContinuity('b1');
    vi.mocked(api.botContinuity).mockClear();
    vi.mocked(api.bots).mockClear();

    expect(await botsState.dreamBot('b1')).toBe(true);

    expect(api.dreamBot).toHaveBeenCalledWith('b1');
    expect(toasts.items.some(item => item.message === 'Dream requested')).toBe(true);
    expect(api.bots).toHaveBeenCalledTimes(1);
    expect(api.botContinuity).toHaveBeenCalledTimes(1);
    expect(api.botContinuity).toHaveBeenCalledWith('b1');
  });

  it('does not fetch continuity for a bot whose panel never opened', async () => {
    vi.mocked(api.bots).mockClear();

    expect(await botsState.dreamBot('b1')).toBe(true);

    expect(api.bots).toHaveBeenCalledTimes(1);
    expect(api.botContinuity).not.toHaveBeenCalled();
  });

  it('surfaces a dream refusal as the server sentence', async () => {
    vi.mocked(api.dreamBot).mockRejectedValueOnce(new Error('The bot is out of budget for today.'));

    expect(await botsState.dreamBot('b1')).toBe(false);

    expect(toasts.items.some(item => item.message === 'The bot is out of budget for today.')).toBe(true);
  });

  it('saves the dream hour through PATCH and refreshes the row', async () => {
    const updated = bot({ dream_hour: 5 });
    vi.mocked(api.patchBot).mockResolvedValue(updated);
    vi.mocked(api.bots).mockResolvedValue([updated]);

    expect(await botsState.setDreamHour('b1', 5)).toBe(true);

    expect(api.patchBot).toHaveBeenCalledWith('b1', { dream_hour: 5 });
    expect(botsState.bots[0].dream_hour).toBe(5);
    expect(toasts.items.some(item => item.message === 'Dream hour saved.')).toBe(true);
    expect(botsState.dreamHourErrorFor('b1')).toBe('');
  });

  it('surfaces invalid_dream_hour, keeps the previous hour and clears the sentence on retry', async () => {
    botsState.bots = [bot({ dream_hour: 3 })];
    vi.mocked(api.bots).mockClear();
    vi.mocked(api.patchBot).mockRejectedValueOnce(
      new Error('The dream hour must be an integer between 0 and 23.')
    );

    expect(await botsState.setDreamHour('b1', 24)).toBe(false);

    expect(botsState.bots[0].dream_hour).toBe(3);
    expect(botsState.dreamHourErrorFor('b1')).toBe(
      'The dream hour must be an integer between 0 and 23.'
    );
    expect(api.bots).not.toHaveBeenCalled();

    const updated = bot({ dream_hour: 4 });
    vi.mocked(api.patchBot).mockResolvedValue(updated);
    vi.mocked(api.bots).mockResolvedValue([updated]);
    expect(await botsState.setDreamHour('b1', 4)).toBe(true);
    expect(botsState.dreamHourErrorFor('b1')).toBe('');
  });

  it('allows a dream exactly when the bot could also wake', () => {
    expect(canDream(bot({ state: 'active' }))).toBe(true);
    expect(canDream(bot({ state: 'paused' }))).toBe(false);
    expect(canDream(bot({ state: 'retired', retired_at_ms: 5 }))).toBe(false);
    expect(canDream(bot({ remaining_today: 0, budget_paused: true }))).toBe(false);
    expect(canDream(bot({ budget_paused: false, remaining_today: undefined }))).toBe(true);
    // The Memory panel reuses the Wake now wording instead of restating it.
    expect(dreamBlockedExplanation(bot({ state: 'paused' }))).toBe(BOT_PAUSED_WAKE_EXPLANATION);
    expect(dreamBlockedExplanation(bot({ state: 'retired', retired_at_ms: 5 }))).toBe(
      BOT_RETIRED_WAKE_EXPLANATION
    );
    expect(dreamBlockedExplanation(bot({ remaining_today: 0 }))).toBe(
      BOT_OUT_OF_BUDGET_EXPLANATION
    );
    expect(dreamBlockedExplanation(bot({ state: 'paused' }))).toBe(
      wakeBlockedExplanation(bot({ state: 'paused' }))
    );
  });

  it('refreshes loaded continuity on the workspace signal and leaves unopened bots idle', async () => {
    await botsState.loadContinuity('b1');
    vi.mocked(api.botContinuity).mockClear();

    botsState.onWorkspaceChanged('bots');

    await vi.waitFor(() => expect(api.botContinuity).toHaveBeenCalledTimes(1));
    expect(api.botContinuity).toHaveBeenCalledWith('b1');
  });

  it('falls back to the default dream hour and shortens a summary message id', () => {
    expect(botDreamHour(bot())).toBe(botDreamHourDefault);
    expect(botDreamHour(bot({ dream_hour: 21 }))).toBe(21);
    expect(botDreamHour(bot({ dream_hour: 24 }))).toBe(botDreamHourDefault);
    expect(botDreamHour(bot({ dream_hour: -1 }))).toBe(botDreamHourDefault);
    expect(messageIdPrefix('msg-0123456789abcdef')).toBe('msg-0123');
    expect(messageIdPrefix(null)).toBe('');
  });
});

describe('bot context and model binding state', () => {
  it('finds the bot owning a conversation and only treats a complete pair as bound', () => {
    const row = bot();
    expect(botForConversation([row], 'conv-b1')).toBe(row);
    expect(botForConversation([row], 'conv-other')).toBeUndefined();
    expect(botForConversation([row], '')).toBeUndefined();

    expect(botModelBinding(row)).toBeNull();
    expect(
      botModelBinding(bot({ model_connection_id: 'conn-1', model_id: 'llama3.1' }))
    ).toEqual({ connectionId: 'conn-1', modelId: 'llama3.1' });
    // A half pair is never guessed.
    expect(botModelBinding(bot({ model_connection_id: 'conn-1' }))).toBeNull();
    expect(botModelBinding(bot({ model_id: 'llama3.1' }))).toBeNull();
  });

  it('loads the composed preview with the selected branch and refreshes it on the signal', async () => {
    await botsState.loadContextPreview('b1', 'branch-1');

    expect(api.botContextPreview).toHaveBeenCalledWith('b1', 'branch-1', {
      profile: 'chat',
      reason: ''
    });
    expect(botsState.contextPreview('b1')?.tail_messages).toBe(80);
    expect(botsState.contextPreviewIsLoading('b1')).toBe(false);

    vi.mocked(api.botContextPreview).mockClear();
    botsState.onWorkspaceChanged('bots');

    await vi.waitFor(() =>
      expect(api.botContextPreview).toHaveBeenCalledWith('b1', 'branch-1', {
        profile: 'chat',
        reason: ''
      })
    );
  });

  it('keeps the last preview and records a plain error when the preview fails', async () => {
    await botsState.loadContextPreview('b1');
    vi.mocked(api.botContextPreview).mockRejectedValue(new Error('Context preview failed.'));

    await botsState.loadContextPreview('b1');

    expect(botsState.contextPreviewErrorFor('b1')).toBe('Context preview failed.');
    // A failed refresh keeps the last payload; it never blocks a send.
    expect(botsState.contextPreview('b1')?.total_bytes).toBe(20_480);
  });

  it('saves the model pair through PATCH and records a refusal', async () => {
    await expect(botsState.setModel('b1', 'conn-1', 'llama3.1')).resolves.toBe(true);
    expect(api.patchBot).toHaveBeenCalledWith('b1', {
      model_connection_id: 'conn-1',
      model_id: 'llama3.1'
    });
    expect(botsState.modelErrorFor('b1')).toBe('');

    vi.mocked(api.patchBot).mockRejectedValue(
      new Error('That provider connection does not exist.')
    );
    await expect(botsState.setModel('b1', 'missing', 'llama3.1')).resolves.toBe(false);
    expect(botsState.modelErrorFor('b1')).toBe('That provider connection does not exist.');
  });

  it('refuses an incomplete model pair without calling the server', async () => {
    await expect(botsState.setModel('b1', '', 'llama3.1')).resolves.toBe(false);
    expect(api.patchBot).not.toHaveBeenCalled();
    expect(botsState.modelErrorFor('b1')).toContain('Choose a connection and a model.');
  });
});
