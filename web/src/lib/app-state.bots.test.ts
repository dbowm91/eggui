import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { app } from './app-state.svelte';
import { botsState } from './bots-state.svelte';
import type { BotContinuity, BotRecord, BotWakeRecord } from './api';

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
});

afterEach(() => {
  vi.restoreAllMocks();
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
});

describe('app-state bot surface', () => {
  it('exposes all, non-retired and retired bots', () => {
    botsState.bots = [
      bot({ id: 'a' }),
      bot({ id: 'p', state: 'paused' }),
      bot({ id: 'r', state: 'retired', retired_at_ms: 2 })
    ];

    expect(app.bots.map(row => row.id)).toEqual(['a', 'p', 'r']);
    expect(app.activeBots.map(row => row.id)).toEqual(['a', 'p']);
    expect(app.retiredBots.map(row => row.id)).toEqual(['r']);
    expect(app.canCreateBot).toBe(true);
  });

  it('mirrors loading, error and busy UI state', () => {
    botsState.loading = true;
    botsState.error = 'Bots could not be loaded.';
    botsState.actionBusy = 'b1';

    expect(app.botsLoading).toBe(true);
    expect(app.botsError).toBe('Bots could not be loaded.');
    expect(app.botActionBusy).toBe('b1');
  });

  it('delegates every lifecycle action to the bots state module', async () => {
    const created = bot();
    const create = vi.spyOn(botsState, 'create').mockResolvedValue(created);
    const rename = vi.spyOn(botsState, 'rename').mockResolvedValue(true);
    const pause = vi.spyOn(botsState, 'pause').mockResolvedValue(true);
    const resume = vi.spyOn(botsState, 'resume').mockResolvedValue(true);
    const retire = vi.spyOn(botsState, 'retire').mockResolvedValue(true);
    const reenlist = vi.spyOn(botsState, 'reenlist').mockResolvedValue(true);
    const remove = vi.spyOn(botsState, 'deleteBot').mockResolvedValue(true);
    const budget = vi.spyOn(botsState, 'setDailyBudget').mockResolvedValue(true);
    const temp = vi.spyOn(botsState, 'tempIncrease').mockResolvedValue(true);
    const wakeBot = vi.spyOn(botsState, 'wakeBot').mockResolvedValue(true);
    const loadWakes = vi.spyOn(botsState, 'loadWakes').mockResolvedValue();
    const loadContinuity = vi.spyOn(botsState, 'loadContinuity').mockResolvedValue();
    const dream = vi.spyOn(botsState, 'dreamBot').mockResolvedValue(true);
    const dreamHour = vi.spyOn(botsState, 'setDreamHour').mockResolvedValue(true);

    expect(await app.createBot('Scout')).toEqual(created);
    expect(await app.renameBot('b1', 'Grace')).toBe(true);
    expect(await app.pauseBot('b1')).toBe(true);
    expect(await app.resumeBot('b1')).toBe(true);
    expect(await app.retireBot('b1')).toBe(true);
    expect(await app.reenlistBot('b1')).toBe(true);
    expect(await app.deleteBot('b1')).toBe(true);
    expect(await app.setBotDailyBudget('b1', 750_000_000)).toBe(true);
    expect(await app.tempIncreaseBot('b1', 5_000_000)).toBe(true);
    expect(await app.wakeBot('b1', 'Check in')).toBe(true);
    expect(await app.loadBotWakes('b1', 10)).toBeUndefined();
    expect(await app.loadBotContinuity('b1')).toBeUndefined();
    expect(await app.dreamBot('b1')).toBe(true);
    expect(await app.setBotDreamHour('b1', 4)).toBe(true);

    expect(create).toHaveBeenCalledWith('Scout');
    expect(rename).toHaveBeenCalledWith('b1', 'Grace');
    expect(pause).toHaveBeenCalledWith('b1');
    expect(resume).toHaveBeenCalledWith('b1');
    expect(retire).toHaveBeenCalledWith('b1');
    expect(reenlist).toHaveBeenCalledWith('b1');
    expect(remove).toHaveBeenCalledWith('b1');
    expect(budget).toHaveBeenCalledWith('b1', 750_000_000);
    expect(temp).toHaveBeenCalledWith('b1', 5_000_000);
    expect(wakeBot).toHaveBeenCalledWith('b1', 'Check in');
    expect(loadWakes).toHaveBeenCalledWith('b1', 10);
    expect(loadContinuity).toHaveBeenCalledWith('b1');
    expect(dream).toHaveBeenCalledWith('b1');
    expect(dreamHour).toHaveBeenCalledWith('b1', 4);
  });

  it('exposes the wake history, loading and error state per bot', () => {
    const row = wake({ id: 'w1' });
    botsState.wakeHistory = { b1: [row] };
    botsState.wakeHistoryLoading = { b1: true };
    botsState.wakeHistoryError = { b1: 'Wake history is unavailable.' };

    expect(app.botWakes('b1')).toEqual([row]);
    expect(app.botWakes('b2')).toEqual([]);
    expect(app.botWakesLoading('b1')).toBe(true);
    expect(app.botWakesLoading('b2')).toBe(false);
    expect(app.botWakesError('b1')).toBe('Wake history is unavailable.');
    expect(app.botWakesError('b2')).toBe('');
  });

  it('exposes continuity, its loading and error state, and the dream gates', () => {
    const payload: BotContinuity = {
      bot_id: 'b1',
      continuity: 'A note.',
      continuity_version: 2,
      last_dream_at_ms: 10,
      dream_hour: 3,
      summary_version: 1,
      summary_updated_at_ms: 9,
      summary_through_message_id: 'msg-1'
    };
    botsState.continuityByBot = { b1: payload };
    botsState.continuityLoading = { b1: true };
    botsState.continuityError = { b1: 'Continuity is unavailable.' };
    botsState.dreamHourError = { b1: 'The dream hour must be between 0 and 23.' };

    expect(app.botContinuity('b1')).toEqual(payload);
    expect(app.botContinuity('b2')).toBeNull();
    expect(app.botContinuityLoading('b1')).toBe(true);
    expect(app.botContinuityLoading('b2')).toBe(false);
    expect(app.botContinuityError('b1')).toBe('Continuity is unavailable.');
    expect(app.botContinuityError('b2')).toBe('');
    expect(app.botDreamHourError('b1')).toBe('The dream hour must be between 0 and 23.');
    expect(app.botDreamHourError('b2')).toBe('');
    expect(app.canDreamBot(bot({ state: 'active' }))).toBe(true);
    expect(app.canDreamBot(bot({ state: 'paused' }))).toBe(false);
  });
});
