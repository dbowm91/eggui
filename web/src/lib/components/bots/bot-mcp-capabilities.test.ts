import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';

vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return {
    ...actual,
    botMcpCapabilities: vi.fn(),
    getBotCapabilities: vi.fn(),
    denyBotCapability: vi.fn(),
    allowBotCapability: vi.fn(),
    setBotAutonomy: vi.fn()
  };
});

import * as api from '../../api';
import BotMcpCapabilities from './BotMcpCapabilities.svelte';
import type { BotCapabilitySummary, BotMcpCapabilities as BotMcpState, BotRecord } from '../../api';

function bot(): BotRecord {
  return {
    id: 'b1', name: 'Ada', icon: 'sparkles', color: 'slate', conversation_id: 'conv-b1', folder_id: 'folder-b1',
    owner_context_enabled: true,
    instructions: null, onboarding: 'complete', state: 'active', pause_reason: null, created_at_ms: 1, updated_at_ms: 1,
    retired_at_ms: null, unread_count: 0, last_activity_at_ms: null, daily_token_budget: 500_000_000,
    temp_budget_extra: 0, temp_budget_until_ms: null, usage_today: 0, allowance_today: 500_000_000,
    remaining_today: 500_000_000, budget_paused: false
  };
}

const mcpState: BotMcpState = {
  capabilities_paused: false, global_mcp_enabled: true, actions_today: 0, actions_per_local_day: 20,
  available_tools: [], grants: [], pending_approvals: [], audit: []
};
let policyState: BotCapabilitySummary;

beforeEach(() => {
  policyState = {
    bot_id: 'b1', autonomous: false,
    servers: [{ id: 'local', name: 'Local tools', enabled: true }],
    denied: [], granted: []
  };
  vi.mocked(api.botMcpCapabilities).mockReset().mockResolvedValue(mcpState);
  vi.mocked(api.getBotCapabilities).mockReset().mockImplementation(async () => policyState);
  vi.mocked(api.denyBotCapability).mockReset().mockImplementation(async (_id, capability) => {
    policyState = { ...policyState, denied: [...policyState.denied, { capability, created_at_ms: 1 }] };
    return { denied: policyState.denied };
  });
  vi.mocked(api.allowBotCapability).mockReset().mockImplementation(async (_id, capability) => {
    policyState = { ...policyState, denied: policyState.denied.filter(item => item.capability !== capability) };
    return { denied: policyState.denied };
  });
  vi.mocked(api.setBotAutonomy).mockReset().mockImplementation(async (_id, autonomous) => {
    policyState = { ...policyState, autonomous };
    return { autonomous };
  });
});

afterEach(() => cleanup());

describe('bot tool and plugin access policy', () => {
  it('shows allowed-by-default posture and lets the owner deny, allow, and toggle autonomy', async () => {
    render(BotMcpCapabilities, { props: { bot: bot() } });

    expect(await screen.findByText('Local tools')).toBeTruthy();
    expect(screen.getByText(/Capabilities are allowed by default/)).toBeTruthy();
    await fireEvent.input(screen.getByLabelText('Capability name'), { target: { value: 'server.tool' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Deny' }));
    expect(api.denyBotCapability).toHaveBeenCalledWith('b1', 'server.tool');
    await screen.findByRole('button', { name: 'Allow server.tool' });

    await fireEvent.click(screen.getByRole('button', { name: 'Allow server.tool' }));
    expect(api.allowBotCapability).toHaveBeenCalledWith('b1', 'server.tool');
    expect(await screen.findByText('No denied capabilities. All tools and plugins are allowed by default.')).toBeTruthy();

    await fireEvent.click(screen.getByRole('button', { name: 'Enable autonomy for Ada' }));
    expect(api.setBotAutonomy).toHaveBeenCalledWith('b1', true);
    expect(await screen.findByRole('button', { name: 'Disable autonomy for Ada' })).toBeTruthy();
  });
});
