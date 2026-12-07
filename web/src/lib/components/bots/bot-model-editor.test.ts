import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, within } from '@testing-library/svelte';

vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return {
    ...actual,
    bots: vi.fn(),
    botChecks: vi.fn(),
    botWakes: vi.fn(),
    botMcpCapabilities: vi.fn(),
    botCapabilityPolicy: vi.fn(),
    getBotCapabilities: vi.fn(),
    patchBot: vi.fn()
  };
});

import BotsSettings from './BotsSettings.svelte';
import * as api from '../../api';
import { app } from '../../app-state.svelte';
import { botsState } from '../../bots-state.svelte';
import { toasts } from '../../toasts.svelte';
import type { BotRecord, Connection } from '../../api';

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

function connection(overrides: Partial<Connection> = {}): Connection {
  return {
    id: 'conn-1',
    name: 'Local models',
    base_url: 'http://127.0.0.1:11434/v1',
    models_url: null,
    authentication_configured: false,
    send_opencode_session: false,
    ...overrides
  };
}

beforeEach(() => {
  vi.mocked(api.bots).mockResolvedValue([]);
  vi.mocked(api.botChecks).mockResolvedValue([]);
  vi.mocked(api.botWakes).mockResolvedValue([]);
  // The MCP panel loads with the settings page. Left unmocked it fails on the
  // relative URL and adds a second alert the model editor test never expects.
  vi.mocked(api.getBotCapabilities).mockResolvedValue({ bot_id: 'b1', autonomous: false, servers: [], denied: [], granted: [] });
  // The capability policy panel loads with the settings page too. Left
  // unmocked it adds a second alert the model editor test never expects.
  vi.mocked(api.botCapabilityPolicy).mockResolvedValue({ bot_id: 'b1', capabilities: [] });
  vi.mocked(api.botMcpCapabilities).mockResolvedValue({
    capabilities_paused: false,
    global_mcp_enabled: true,
    actions_today: 0,
    actions_per_local_day: 0,
    available_tools: [],
    grants: [],
    pending_approvals: [],
    audit: []
  });
  vi.mocked(api.patchBot).mockResolvedValue(bot());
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
  botsState.modelError = {};
  app.connections = [connection()];
  app.modelsByConnection = { 'conn-1': [{ id: 'llama3.1', owned_by: null }] };
  app.checkingId = '';
  toasts.clear();
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  toasts.clear();
  botsState.bots = [];
  botsState.modelError = {};
  botsState.wakeHistory = {};
  botsState.wakeHistoryLoading = {};
  botsState.wakeHistoryError = {};
  botsState.checksByBot = {};
  botsState.checksLoading = {};
  botsState.checksError = {};
  botsState.checkBusy = {};
  botsState.checkActionError = {};
  app.connections = [];
  app.modelsByConnection = {};
  app.checkingId = '';
});

describe('Settings bot model row', () => {
  it('shows the bound connection and model', () => {
    botsState.bots = [bot({ model_connection_id: 'conn-1', model_id: 'llama3.1' })];
    render(BotsSettings);

    const row = screen.getByRole('region', { name: 'Model for Ada' });
    expect(within(row).getByText('Local models')).toBeTruthy();
    expect(within(row).getByText('llama3.1')).toBeTruthy();
    expect(row.textContent).not.toContain('No model bound yet');
    expect(within(row).getByRole('button', { name: 'Change model for Ada' })).toBeTruthy();
  });

  it('explains the empty binding', () => {
    botsState.bots = [bot()];
    render(BotsSettings);

    const row = screen.getByRole('region', { name: 'Model for Ada' });
    expect(row.textContent).toContain(
      'No model bound yet — send the bot a message or choose one here.'
    );
    expect(within(row).getByRole('button', { name: 'Choose model for Ada' })).toBeTruthy();
  });

  it('saves the pair and renders the refreshed binding', async () => {
    botsState.bots = [bot()];
    vi.mocked(api.bots).mockResolvedValue([
      bot({ model_connection_id: 'conn-1', model_id: 'llama3.1' })
    ]);
    render(BotsSettings);

    await fireEvent.click(screen.getByRole('button', { name: 'Choose model for Ada' }));
    await fireEvent.change(screen.getByRole('combobox', { name: 'Model for Ada' }), {
      target: { value: 'llama3.1' }
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Save model' }));

    await vi.waitFor(() =>
      expect(api.patchBot).toHaveBeenCalledWith('b1', {
        model_connection_id: 'conn-1',
        model_id: 'llama3.1'
      })
    );
    await vi.waitFor(() => expect(api.bots).toHaveBeenCalledTimes(1));
    expect(await screen.findByText('llama3.1')).toBeTruthy();
    expect(screen.getByText('Local models')).toBeTruthy();
    expect(toasts.items.some(item => item.message === 'Model binding saved.')).toBe(true);
  });

  it('shows the server sentence for a refused binding and keeps the previous pair', async () => {
    botsState.bots = [bot({ model_connection_id: 'conn-1', model_id: 'llama3.1' })];
    vi.mocked(api.patchBot).mockRejectedValue(
      new Error('That provider connection does not exist.')
    );
    render(BotsSettings);

    await fireEvent.click(screen.getByRole('button', { name: 'Change model for Ada' }));
    await fireEvent.input(screen.getByRole('textbox', { name: 'Model ID for Ada' }), {
      target: { value: 'mistral' }
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Use model ID for Ada' }));
    await fireEvent.click(screen.getByRole('button', { name: 'Save model' }));

    expect(await screen.findByRole('alert')).toHaveProperty(
      'textContent',
      'That provider connection does not exist.'
    );
    // A refused save never writes optimistically.
    expect(api.bots).not.toHaveBeenCalled();
    expect(
      (document.querySelector('[data-bot-model-binding]') as HTMLElement).textContent
    ).toContain('llama3.1');
  });
});
