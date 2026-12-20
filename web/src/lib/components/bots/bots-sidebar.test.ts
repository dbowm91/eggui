import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { tick } from 'svelte';

vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return {
    ...actual,
    bots: vi.fn(),
    botWakes: vi.fn(),
    patchBot: vi.fn(),
    tempIncreaseBot: vi.fn(),
    pauseBot: vi.fn(),
    resumeBot: vi.fn(),
    retireBot: vi.fn(),
    wakeBot: vi.fn()
  };
});

import SidebarContent from '../layout/SidebarContent.svelte';
import * as api from '../../api';
import { app } from '../../app-state.svelte';
import { botsState } from '../../bots-state.svelte';
import { formatDayDivider } from '../../format';
import { scheduledState } from '../../scheduled-state.svelte';
import type { BotRecord } from '../../api';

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

function navLabels(container: HTMLElement): string[] {
  return Array.from(container.querySelectorAll<HTMLElement>('.sidebar-nav .nav-row')).map(
    row => row.textContent?.replace(/\s+/g, ' ').trim() ?? ''
  );
}

async function openBotMenu(name = 'Ada'): Promise<HTMLElement> {
  await fireEvent.click(screen.getByRole('button', { name: `Bot actions for ${name}` }));
  await tick();
  return vi.waitFor(() => {
    const menu = document.querySelector<HTMLElement>('.bot-menu-content');
    if (!menu) throw new Error('Bot menu did not open');
    return menu;
  });
}

function menuItems(menu: HTMLElement): HTMLElement[] {
  return Array.from(menu.querySelectorAll<HTMLElement>('[role="menuitem"]'));
}

beforeEach(() => {
  vi.mocked(api.bots).mockResolvedValue([]);
  vi.mocked(api.botWakes).mockResolvedValue([]);
  vi.mocked(api.patchBot).mockResolvedValue(bot());
  vi.mocked(api.tempIncreaseBot).mockResolvedValue(bot());
  vi.mocked(api.pauseBot).mockResolvedValue(bot({ state: 'paused' }));
  vi.mocked(api.resumeBot).mockResolvedValue(bot());
  vi.mocked(api.retireBot).mockResolvedValue(bot({ state: 'retired', retired_at_ms: 5 }));
  vi.mocked(api.wakeBot).mockResolvedValue({
    id: 'w1',
    attempt: 0,
    retry_of: null,
    bot_id: 'b1',
    trigger: 'manual',
    reason: 'Owner requested a wake.',
    state: 'queued',
    scheduled_for_ms: 1,
    claimed_at_ms: null,
    started_at_ms: null,
    finished_at_ms: null,
    run_id: null,
    error_code: null,
    error_message: null,
    created_at_ms: 1
  });
  app.conversations = [];
  app.folders = [];
  app.selectedConversationId = '';
  app.showArchived = false;
  app.sidebarOpen = false;
  app.sidebarSections = { pinned: true, projects: true, recents: true };
  botsState.bots = [];
  scheduledState.tasks = [];
  scheduledState.unread = 0;
  window.location.hash = '';
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  botsState.bots = [];
  app.conversations = [];
  app.sidebarOpen = false;
  window.location.hash = '';
});

describe('SidebarContent bots block', () => {
  it('renders no divider and no rows when there are no bots', () => {
    const { container } = render(SidebarContent);

    expect(container.querySelector('.sidebar-bots-divider')).toBeNull();
    expect(container.querySelector('[data-bot-id]')).toBeNull();
    const labels = navLabels(container);
    expect(labels[labels.length - 1]).toContain('Show archive');
  });

  it('renders an icon-and-name row immediately after Show archive', () => {
    botsState.bots = [bot({ name: 'Ada' })];
    const { container } = render(SidebarContent);

    expect(container.querySelector('.sidebar-bots-divider')).not.toBeNull();
    const labels = navLabels(container);
    const archive = labels.findIndex(label => label.includes('Show archive'));
    expect(archive).toBeGreaterThanOrEqual(0);
    expect(labels[archive + 1]).toBe('Ada');
    expect(screen.getByRole('button', { name: 'Ada' })).toBeTruthy();
  });

  it('shows the unread dot with an accessible count', () => {
    botsState.bots = [bot({ name: 'Ada', unread_count: 1 })];
    const { container } = render(SidebarContent);

    const dot = container.querySelector('.sidebar-nav .nav-dot');
    expect(dot).not.toBeNull();
    expect(dot?.getAttribute('aria-label')).toBe('1 unread notification');
  });

  it('pluralises the unread dot label', () => {
    botsState.bots = [bot({ name: 'Ada', unread_count: 2 })];
    const { container } = render(SidebarContent);
    expect(container.querySelector('.sidebar-nav .nav-dot')?.getAttribute('aria-label')).toBe(
      '2 unread notifications'
    );
  });

  it('marks a paused row with is-paused and a text state', () => {
    botsState.bots = [bot({ name: 'Ada', state: 'paused' })];
    const { container } = render(SidebarContent);

    const row = container.querySelector<HTMLElement>('.bot-row');
    expect(row).not.toBeNull();
    expect(row?.classList.contains('is-paused')).toBe(true);
    expect(row?.textContent).toContain('Paused');
  });

  it('does not mark an active row as paused', () => {
    botsState.bots = [bot({ name: 'Ada', state: 'active' })];
    const { container } = render(SidebarContent);

    const row = container.querySelector<HTMLElement>('.bot-row');
    expect(row?.classList.contains('is-paused')).toBe(false);
    expect(row?.textContent).not.toContain('Paused');
  });

  it('marks a budget pause distinctly from an owner pause', () => {
    botsState.bots = [
      bot({
        name: 'Ada',
        state: 'active',
        usage_today: 500_000_000,
        remaining_today: 0,
        budget_paused: true
      })
    ];
    const { container } = render(SidebarContent);

    const row = container.querySelector<HTMLElement>('.bot-row');
    expect(row?.classList.contains('is-out-of-budget')).toBe(true);
    expect(row?.classList.contains('is-paused')).toBe(false);
    // Not colour-only: the row states the reason for assistive technology.
    expect(row?.textContent).toContain('Out of budget');
  });

  it('never renders a retired bot', () => {
    botsState.bots = [
      bot({ id: 'live', name: 'Ada' }),
      bot({ id: 'old', name: 'Old Friend', state: 'retired', retired_at_ms: 5 })
    ];
    render(SidebarContent);

    expect(screen.getByText('Ada')).toBeTruthy();
    expect(screen.queryByText('Old Friend')).toBeNull();
  });

  it('updates the row when a rename replaces the list', async () => {
    botsState.bots = [bot({ name: 'Ada' })];
    render(SidebarContent);
    expect(screen.getByText('Ada')).toBeTruthy();

    botsState.bots = [bot({ name: 'Grace' })];
    await tick();

    expect(screen.getByText('Grace')).toBeTruthy();
    expect(screen.queryByText('Ada')).toBeNull();
  });

  it('opens the bot conversation and closes the sidebar on click', async () => {
    botsState.bots = [bot({ name: 'Ada', conversation_id: 'conv-1' })];
    app.sidebarOpen = true;
    render(SidebarContent);

    await fireEvent.click(screen.getByRole('button', { name: 'Ada' }));

    expect(window.location.hash).toBe('#/chat/conv-1');
    expect(app.sidebarOpen).toBe(false);
  });

  it('labels the menu trigger and puts Wake now before Budget, Temp increase, Pause/Start and Retire', async () => {
    botsState.bots = [bot({ name: 'Ada' })];
    render(SidebarContent);

    const menu = await openBotMenu('Ada');
    expect(screen.getByRole('button', { name: 'Bot actions for Ada' })).toBeTruthy();
    expect(menuItems(menu).map(item => item.textContent?.replace(/\s+/g, ' ').trim())).toEqual([
      'Wake now',
      'Budget…',
      'Temp increase',
      'Pause',
      'Retire'
    ]);
  });

  it('shows a working indicator with screen-reader text only while a wake runs', () => {
    botsState.bots = [bot({ name: 'Ada', wake_running: true })];
    const { container } = render(SidebarContent);

    expect(container.querySelector('.bot-working-dot')).not.toBeNull();
    expect(screen.getByText('Working')).toBeTruthy();
    // Not motion-only: the row states the state in text.
    expect(container.querySelector('.bot-row')?.textContent).toContain('Working');
  });

  it('hides the working indicator when no wake is running', () => {
    botsState.bots = [bot({ name: 'Ada', wake_running: false })];
    const { container } = render(SidebarContent);

    expect(container.querySelector('.bot-working-dot')).toBeNull();
    expect(screen.queryByText('Working')).toBeNull();
  });

  it('hides the working indicator when the bot is out of budget', () => {
    botsState.bots = [
      bot({ name: 'Ada', wake_running: true, remaining_today: 0, budget_paused: true })
    ];
    const { container } = render(SidebarContent);

    expect(container.querySelector('.bot-working-dot')).toBeNull();
    expect(screen.queryByText('Working')).toBeNull();
    expect(container.querySelector('.bot-row')?.classList.contains('is-out-of-budget')).toBe(true);
  });

  it('keeps the unread dot alongside the working indicator', () => {
    botsState.bots = [bot({ name: 'Ada', wake_running: true, unread_count: 2 })];
    const { container } = render(SidebarContent);

    expect(container.querySelector('.bot-working-dot')).not.toBeNull();
    expect(container.querySelector('.nav-dot')?.getAttribute('aria-label')).toBe(
      '2 unread notifications'
    );
  });

  it('shows the next wake and today’s wake count against the cap in the menu', async () => {
    const at = new Date();
    at.setHours(14, 5, 0, 0);
    botsState.bots = [
      bot({
        name: 'Ada',
        next_wake_at_ms: at.getTime(),
        wakes_today: 3,
        wake_cap_per_day: 48
      })
    ];
    render(SidebarContent);

    const menu = await openBotMenu('Ada');
    const next = menu.querySelector<HTMLElement>('.bot-wake-next')?.textContent?.trim();
    expect(next).toBe(`Next wake ${formatDayDivider(at.getTime())}`);
    expect(menu.textContent?.replace(/\s+/g, ' ')).toContain('Wakes today 3 / 48');
  });

  it('shows the default cap and no scheduled wake when the row carries neither', async () => {
    botsState.bots = [bot({ name: 'Ada' })];
    render(SidebarContent);

    const menu = await openBotMenu('Ada');
    expect(menu.querySelector<HTMLElement>('.bot-wake-next')?.textContent?.trim()).toBe(
      'No wake scheduled'
    );
    expect(menu.textContent?.replace(/\s+/g, ' ')).toContain('Wakes today 0 / 288');
  });

  it('disables Wake now on a paused bot and explains why', async () => {
    botsState.bots = [bot({ name: 'Ada', state: 'paused' })];
    render(SidebarContent);
    const wake = vi.spyOn(app, 'wakeBot').mockResolvedValue(true);

    const menu = await openBotMenu('Ada');
    const wakeNow = menuItems(menu).find(item => item.textContent?.includes('Wake now'));
    expect(wakeNow).toBeTruthy();
    expect(wakeNow?.getAttribute('aria-disabled')).toBe('true');
    expect(menu.textContent).toContain('This bot is paused. Start it before waking it.');

    await fireEvent.click(wakeNow as HTMLElement);
    expect(wake).not.toHaveBeenCalled();
    expect(api.wakeBot).not.toHaveBeenCalled();
  });

  it('disables Wake now out of budget and explains recovery once', async () => {
    botsState.bots = [
      bot({ name: 'Ada', remaining_today: 0, budget_paused: true })
    ];
    render(SidebarContent);

    const menu = await openBotMenu('Ada');
    const wakeNow = menuItems(menu).find(item => item.textContent?.includes('Wake now'));
    expect(wakeNow).toBeTruthy();
    expect(wakeNow?.getAttribute('aria-disabled')).toBe('true');
    // Wake now and Start are both blocked for the same reason; state it once.
    const explanation =
      'Out of budget for today. Raise the daily budget or add a temporary increase to start this bot.';
    expect((menu.textContent ?? '').split(explanation)).toHaveLength(2);

    await fireEvent.click(wakeNow as HTMLElement);
    expect(api.wakeBot).not.toHaveBeenCalled();
  });

  it('requests a wake from the menu and refreshes the row', async () => {
    const row = bot({ name: 'Ada' });
    botsState.bots = [row];
    vi.mocked(api.bots).mockResolvedValue([row]);
    render(SidebarContent);

    const menu = await openBotMenu('Ada');
    const wakeNow = menuItems(menu).find(item => item.textContent?.includes('Wake now'));
    await fireEvent.click(wakeNow as HTMLElement);

    await vi.waitFor(() => expect(api.wakeBot).toHaveBeenCalledWith('b1', undefined));
    await vi.waitFor(() => expect(api.bots).toHaveBeenCalledTimes(1));
  });

  it('closes the menu with Escape and returns focus to its trigger', async () => {
    botsState.bots = [bot({ name: 'Ada' })];
    render(SidebarContent);
    const trigger = screen.getByRole('button', { name: 'Bot actions for Ada' }) as HTMLElement;

    const menu = await openBotMenu('Ada');
    await fireEvent.keyDown(menu, { key: 'Escape' });

    await vi.waitFor(() => expect(document.querySelector('.bot-menu-content')).toBeNull());
    await vi.waitFor(() => expect(document.activeElement).toBe(trigger));
  });

  it('disables Start at a zero allowance and explains why', async () => {
    botsState.bots = [
      bot({ name: 'Ada', state: 'paused', remaining_today: 0, budget_paused: true })
    ];
    render(SidebarContent);

    const menu = await openBotMenu('Ada');
    const start = menuItems(menu).find(item => item.textContent?.includes('Start'));
    expect(start).toBeTruthy();
    expect(start?.getAttribute('aria-disabled')).toBe('true');
    expect(menu.textContent?.replace(/\s+/g, ' ')).toContain(
      'Out of budget for today. Raise the daily budget or add a temporary increase'
    );

    await fireEvent.click(start as HTMLElement);
    expect(api.resumeBot).not.toHaveBeenCalled();
  });

  it('disables Pause while the system has the bot budget-paused', async () => {
    botsState.bots = [
      bot({ name: 'Ada', state: 'active', remaining_today: 0, budget_paused: true })
    ];
    render(SidebarContent);

    const menu = await openBotMenu('Ada');
    const pause = menuItems(menu).find(item => item.textContent?.includes('Pause'));
    expect(pause).toBeTruthy();
    expect(pause?.getAttribute('aria-disabled')).toBe('true');

    await fireEvent.click(pause as HTMLElement);
    expect(api.pauseBot).not.toHaveBeenCalled();
  });

  it('saves a daily budget from the menu and refreshes the row', async () => {
    const row = bot({ name: 'Ada' });
    botsState.bots = [row];
    const updated = bot({ daily_token_budget: 600_000_000, allowance_today: 600_000_000, remaining_today: 600_000_000 });
    vi.mocked(api.patchBot).mockResolvedValue(updated);
    vi.mocked(api.bots).mockResolvedValue([updated]);
    render(SidebarContent);

    const menu = await openBotMenu('Ada');
    const budgetItem = menuItems(menu).find(item => item.textContent?.includes('Budget…'));
    await fireEvent.click(budgetItem as HTMLElement);
    const input = await screen.findByLabelText('Daily token budget for Ada');
    await fireEvent.input(input, { target: { value: '600000000' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save daily budget for Ada' }));

    await vi.waitFor(() =>
      expect(api.patchBot).toHaveBeenCalledWith('b1', { daily_token_budget: 600_000_000 })
    );
    expect(api.bots).toHaveBeenCalledTimes(1);
  });

  it('shows calls that reported no usage in the budget menu', async () => {
    botsState.bots = [bot({ name: 'Ada', usage_today: 1_200, unmetered_today: 3 })];
    render(SidebarContent);

    const menu = await openBotMenu('Ada');
    const budgetItem = menuItems(menu).find(item => item.textContent?.includes('Budget…'));
    await fireEvent.click(budgetItem as HTMLElement);

    const usage = await vi.waitFor(() => {
      const line = document.querySelector<HTMLElement>('.bot-budget-unmetered');
      if (!line) throw new Error('Unmetered count did not render');
      return line;
    });
    expect(usage.textContent?.replace(/\s+/g, ' ').trim()).toBe(
      '3 calls reported no usage today. They are recorded but cannot be charged.'
    );
  });

  it('applies a temporary increase and refreshes the row out of the budget pause', async () => {
    const until = Date.now() + 3_600_000;
    botsState.bots = [
      bot({
        name: 'Ada',
        state: 'active',
        usage_today: 500_000_000,
        remaining_today: 0,
        budget_paused: true
      })
    ];
    const updated = bot({
      temp_budget_extra: 2_000_000,
      temp_budget_until_ms: until,
      allowance_today: 502_000_000,
      remaining_today: 502_000_000,
      budget_paused: false
    });
    vi.mocked(api.tempIncreaseBot).mockResolvedValue(updated);
    vi.mocked(api.bots).mockResolvedValue([updated]);
    const { container } = render(SidebarContent);
    expect(container.querySelector('.bot-row')?.classList.contains('is-out-of-budget')).toBe(true);

    const menu = await openBotMenu('Ada');
    const tempItem = menuItems(menu).find(item => item.textContent?.includes('Temp increase'));
    await fireEvent.click(tempItem as HTMLElement);
    const input = await screen.findByLabelText('Temporary increase for Ada');
    await fireEvent.input(input, { target: { value: '2000000' } });
    await fireEvent.click(
      screen.getByRole('button', { name: 'Apply temporary increase for Ada' })
    );

    await vi.waitFor(() =>
      expect(api.tempIncreaseBot).toHaveBeenCalledWith('b1', 2_000_000)
    );
    await vi.waitFor(() =>
      expect(container.querySelector('.bot-row')?.classList.contains('is-out-of-budget')).toBe(false)
    );
    expect(container.querySelector('.bot-row')?.textContent).not.toContain('Out of budget');
  });
});
