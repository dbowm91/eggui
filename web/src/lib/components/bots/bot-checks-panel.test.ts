import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, within } from '@testing-library/svelte';

vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return {
    ...actual,
    bots: vi.fn(),
    botChecks: vi.fn(),
    patchBotCheck: vi.fn(),
    deleteBotCheck: vi.fn(),
    runBotCheck: vi.fn()
  };
});

import BotChecksPanel from './BotChecksPanel.svelte';
import * as api from '../../api';
import { app } from '../../app-state.svelte';
import { botsState } from '../../bots-state.svelte';
import { confirmDialog } from '../../confirm.svelte';
import { formatAbsoluteTimestamp } from '../../format';
import type { BotCheck, BotCheckRun, BotRecord } from '../../api';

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

function run(overrides: Partial<BotCheckRun> = {}): BotCheckRun {
  return {
    id: 'r1',
    check_id: 'c1',
    started_at_ms: 1_000,
    finished_at_ms: 2_000,
    exit_code: 0,
    output_digest: null,
    output_excerpt: null,
    outcome: 'quiet',
    wake_id: null,
    error_code: null,
    error_message: null,
    ...overrides
  };
}

function check(overrides: Partial<BotCheck> = {}): BotCheck {
  return {
    id: 'c1',
    bot_id: 'b1',
    name: 'Nightly log',
    script_path: 'checks/c1.sh',
    language: 'sh',
    network: 'none',
    interval_seconds: 300,
    condition: 'changed',
    state: 'active',
    next_run_at_ms: null,
    last_run_at_ms: null,
    last_exit_code: null,
    last_output_digest: null,
    consecutive_failures: 0,
    created_at_ms: 1,
    updated_at_ms: 1,
    script: '#!/bin/sh\necho hello\n',
    last_run: null,
    ...overrides
  };
}

function resetChecksState() {
  botsState.checksByBot = {};
  botsState.checksLoading = {};
  botsState.checksError = {};
  botsState.checkBusy = {};
  botsState.checkActionError = {};
}

async function renderChecks(rows: BotCheck[]): Promise<HTMLElement> {
  vi.mocked(api.botChecks).mockResolvedValue(rows);
  render(BotChecksPanel, { props: { bot: bot() } });
  if (!rows.length) {
    await screen.findByText('No checks yet. Ask the bot to create one.');
    return screen.getByRole('region', { name: 'Checks for Ada' });
  }
  await screen.findByRole('list', { name: 'Checks for Ada' });
  return screen.getByRole('region', { name: 'Checks for Ada' });
}

beforeEach(() => {
  vi.mocked(api.bots).mockResolvedValue([]);
  vi.mocked(api.botChecks).mockResolvedValue([]);
  vi.mocked(api.patchBotCheck).mockResolvedValue(check());
  vi.mocked(api.deleteBotCheck).mockResolvedValue(undefined);
  vi.mocked(api.runBotCheck).mockResolvedValue(undefined);
  botsState.bots = [];
  botsState.loading = false;
  botsState.error = '';
  botsState.actionBusy = '';
  resetChecksState();
});

afterEach(() => {
  cleanup();
  confirmDialog.cancel();
  vi.restoreAllMocks();
  botsState.bots = [];
  botsState.loading = false;
  botsState.error = '';
  botsState.actionBusy = '';
  resetChecksState();
});

describe('Settings bot checks panel', () => {
  it('renders each check with its state, interval, condition, runs, digest and excerpt', async () => {
    const next = new Date(2026, 10, 14, 9, 0, 0).getTime();
    const started = new Date(2026, 10, 13, 8, 30, 0).getTime();
    const panel = await renderChecks([
      check({
        next_run_at_ms: next,
        last_run_at_ms: started,
        last_exit_code: 1,
        last_output_digest: 'abcdef0123456789abcdef',
        last_run: run({
          outcome: 'matched',
          exit_code: 1,
          started_at_ms: started,
          output_digest: 'abcdef0123456789abcdef',
          output_excerpt: 'line one\nline two'
        })
      }),
      check({
        id: 'c2',
        name: 'Weekly report',
        script_path: 'checks/c2.py',
        language: 'python',
        network: 'nat',
        interval_seconds: 7200,
        condition: 'always',
        state: 'paused',
        script: null
      })
    ]);

    const rows = within(panel).getAllByRole('listitem');
    expect(rows).toHaveLength(2);
    expect(
      within(panel).getByText(
        'A Python check runs as a program: it can call fetch and memory_search through tool(), up to 8 rounds per run.'
      )
    ).toBeTruthy();

    const first = rows[0];
    expect(within(first).getByText('Nightly log')).toBeTruthy();
    expect(within(first).getByText('Active')).toBeTruthy();
    expect(within(first).getByText('sh · network off')).toBeTruthy();
    expect(within(first).getByText(/every 5 minutes · Output changed/)).toBeTruthy();
    expect(
      within(first).getByText(
        `Last run matched · exit 1 · ${formatAbsoluteTimestamp(started)}`
      )
    ).toBeTruthy();
    expect(within(first).getByText(`Next run ${formatAbsoluteTimestamp(next)}`)).toBeTruthy();
    expect(within(first).getByText('Digest abcdef012345…')).toBeTruthy();
    expect(within(first).getByLabelText('Last output for Nightly log').textContent).toBe(
      'line one\nline two'
    );

    const second = rows[1];
    expect(within(second).getByText('Paused')).toBeTruthy();
    expect(within(second).getByText('Python · network on')).toBeTruthy();
    expect(within(second).getByText(/every 2 hours · Always/)).toBeTruthy();
    expect(within(second).getByText('No runs yet')).toBeTruthy();
    expect(second.getAttribute('data-check-state')).toBe('paused');
    expect(second.getAttribute('data-check-condition')).toBe('always');
  });

  it('shows the empty state when the bot has no checks', async () => {
    await renderChecks([]);

    expect(screen.getByText('No checks yet. Ask the bot to create one.')).toBeTruthy();
  });

  it('pauses an active check and reloads the list', async () => {
    vi.mocked(api.botChecks)
      .mockResolvedValueOnce([check()])
      .mockResolvedValueOnce([check({ state: 'paused' })]);
    render(BotChecksPanel, { props: { bot: bot() } });
    await screen.findByRole('list', { name: 'Checks for Ada' });

    await fireEvent.click(screen.getByRole('button', { name: 'Pause check Nightly log' }));

    await vi.waitFor(() =>
      expect(api.patchBotCheck).toHaveBeenCalledWith('b1', 'c1', { state: 'paused' })
    );
    await vi.waitFor(() => expect(api.botChecks).toHaveBeenCalledTimes(2));
    expect(await screen.findByText('Paused')).toBeTruthy();
  });

  it('resumes a paused check through the same patch route', async () => {
    vi.mocked(api.botChecks)
      .mockResolvedValueOnce([check({ state: 'paused' })])
      .mockResolvedValueOnce([check({ state: 'active' })]);
    render(BotChecksPanel, { props: { bot: bot() } });
    await screen.findByRole('list', { name: 'Checks for Ada' });

    await fireEvent.click(screen.getByRole('button', { name: 'Resume check Nightly log' }));

    await vi.waitFor(() =>
      expect(api.patchBotCheck).toHaveBeenCalledWith('b1', 'c1', { state: 'active' })
    );
    await vi.waitFor(() => expect(api.botChecks).toHaveBeenCalledTimes(2));
  });

  it('deletes a check only after confirmation and reloads the list', async () => {
    const ask = vi.spyOn(confirmDialog, 'ask').mockResolvedValue(true);
    vi.mocked(api.botChecks)
      .mockResolvedValueOnce([check()])
      .mockResolvedValueOnce([]);
    render(BotChecksPanel, { props: { bot: bot() } });
    await screen.findByRole('list', { name: 'Checks for Ada' });

    await fireEvent.click(screen.getByRole('button', { name: 'Delete check Nightly log' }));

    expect(ask).toHaveBeenCalledTimes(1);
    expect(ask.mock.calls[0][0].message).toMatch(/run history/i);
    expect(ask.mock.calls[0][0].danger).toBe(true);
    await vi.waitFor(() => expect(api.deleteBotCheck).toHaveBeenCalledWith('b1', 'c1'));
    await vi.waitFor(() => expect(api.botChecks).toHaveBeenCalledTimes(2));
    expect(await screen.findByText('No checks yet. Ask the bot to create one.')).toBeTruthy();
  });

  it('leaves a check alone when the delete confirmation is cancelled', async () => {
    vi.spyOn(confirmDialog, 'ask').mockResolvedValue(false);
    await renderChecks([check()]);

    await fireEvent.click(screen.getByRole('button', { name: 'Delete check Nightly log' }));

    expect(api.deleteBotCheck).not.toHaveBeenCalled();
    expect(screen.getByText('Nightly log')).toBeTruthy();
  });

  it('runs a check now with a POST and then reloads the list', async () => {
    const started = new Date(2026, 10, 13, 8, 30, 0).getTime();
    vi.mocked(api.botChecks)
      .mockResolvedValueOnce([check()])
      .mockResolvedValueOnce([
        check({ last_run: run({ outcome: 'matched', exit_code: 1, started_at_ms: started }) })
      ]);
    render(BotChecksPanel, { props: { bot: bot() } });
    await screen.findByRole('list', { name: 'Checks for Ada' });

    await fireEvent.click(screen.getByRole('button', { name: 'Run now Nightly log' }));

    await vi.waitFor(() => expect(api.runBotCheck).toHaveBeenCalledWith('b1', 'c1'));
    await vi.waitFor(() => expect(api.botChecks).toHaveBeenCalledTimes(2));
    expect(vi.mocked(api.runBotCheck).mock.invocationCallOrder[0]).toBeLessThan(
      vi.mocked(api.botChecks).mock.invocationCallOrder[1]
    );
    expect(
      await screen.findByText(
        `Last run matched · exit 1 · ${formatAbsoluteTimestamp(started)}`
      )
    ).toBeTruthy();
  });

  it('shows the failed-run sentence with the server message', async () => {
    await renderChecks([
      check({
        last_run: run({
          outcome: 'failed',
          exit_code: 2,
          error_code: 'timeout',
          error_message: 'The check timed out after 120 seconds.'
        })
      })
    ]);

    const row = screen.getByText('Nightly log').closest('li');
    expect(row).toBeTruthy();
    expect(within(row as HTMLElement).getByText(/Last run failed · exit 2/)).toBeTruthy();
    expect(
      within(row as HTMLElement).getByText('The check timed out after 120 seconds.')
    ).toBeTruthy();
  });

  it('shows a read-only script preview and copies the script', async () => {
    const copy = vi.spyOn(app, 'copyMessage').mockResolvedValue();
    await renderChecks([check()]);

    const summary = screen.getByText(/Script · checks\/c1\.sh/);
    await fireEvent.click(summary);
    expect(screen.getByLabelText('Script for Nightly log').textContent).toBe(
      '#!/bin/sh\necho hello\n'
    );
    expect(screen.queryByRole('textbox')).toBeNull();

    await fireEvent.click(screen.getByRole('button', { name: 'Copy script for Nightly log' }));
    expect(copy).toHaveBeenCalledWith('#!/bin/sh\necho hello\n');
  });

  it('shows the load error and retries into the list', async () => {
    vi.mocked(api.botChecks).mockRejectedValueOnce(new Error('Checks could not be loaded.'));
    render(BotChecksPanel, { props: { bot: bot() } });

    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toContain('Checks could not be loaded.');

    vi.mocked(api.botChecks).mockResolvedValueOnce([check()]);
    await fireEvent.click(screen.getByRole('button', { name: 'Retry loading checks for Ada' }));

    expect(await screen.findByRole('list', { name: 'Checks for Ada' })).toBeTruthy();
    expect(screen.queryByRole('alert')).toBeNull();
  });
});
