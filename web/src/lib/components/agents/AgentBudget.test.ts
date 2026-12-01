import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';

vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return { ...actual, patchAgent: vi.fn(), manageAgentLifecycle: vi.fn() };
});

import * as api from '../../api';
import AgentBudget from './AgentBudget.svelte';
import type { AgentTreeNode } from '../../api';

function agent(id: string, parent: string | null, budget: number): AgentTreeNode {
  return {
    id, bot_id: parent ? null : 'bot-root', kind: parent ? 'lead' : 'main', parent_agent_id: parent,
    depth: parent ? 1 : 0, lifetime: 'persistent', state: 'active', name: id, instructions: null,
    conversation_id: null, folder_id: null, workspace_id: null, model_connection_id: null, model_id: null,
    slot_budget: 2, daily_token_budget: budget, budget_percent: null, workspace_mode: 'share', tools: [], tools_mode: 'restricted', created_at_ms: 1, updated_at_ms: 1, retired_at_ms: null,
    archived_at_ms: null, superseded_by: null, slots_used: 0, slots_available: 2, active_group: null,
    last_activity_at_ms: 0, children: []
  };
}

async function raise(amount: string): Promise<void> {
  await fireEvent.input(screen.getByLabelText('Adjust allocation'), { target: { value: amount } });
  await fireEvent.click(screen.getByRole('button', { name: 'Raise' }));
}

beforeEach(() => {
  vi.mocked(api.patchAgent).mockReset().mockResolvedValue(agent('child', 'root', 0) as never);
  vi.mocked(api.manageAgentLifecycle).mockReset().mockResolvedValue({ agent: agent('child', 'root', 0) } as never);
});
afterEach(cleanup);

describe('AgentBudget', () => {
  // PATCH refuses to raise a child on purpose: only the parent or the owner may
  // allocate more, and the owner's route is the lifecycle action. Sending the
  // raise to PATCH made this button always fail with 409.
  it('raises a child allocation through the owner lifecycle action', async () => {
    render(AgentBudget, { props: { agent: agent('child', 'root', 1_000) } });
    await raise('500');
    await waitFor(() => expect(api.manageAgentLifecycle).toHaveBeenCalledTimes(1));
    expect(api.manageAgentLifecycle).toHaveBeenCalledWith('child', {
      action: 'budget',
      reason: 'Owner raised the token allocation from the agent console.',
      budget: 1_500
    });
    expect(api.patchAgent).not.toHaveBeenCalled();
  });

  it('raises a root allocation through PATCH, because that budget is the bot ledger', async () => {
    render(AgentBudget, { props: { agent: agent('root', null, 10_000) } });
    await raise('1000');
    await waitFor(() => expect(api.patchAgent).toHaveBeenCalledWith('root', { daily_token_budget: 11_000 }));
    expect(api.manageAgentLifecycle).not.toHaveBeenCalled();
  });

  it('lowers a child allocation through PATCH, which is the permitted direction', async () => {
    render(AgentBudget, { props: { agent: agent('child', 'root', 1_000) } });
    await fireEvent.input(screen.getByLabelText('Adjust allocation'), { target: { value: '400' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Lower' }));
    await waitFor(() => expect(api.patchAgent).toHaveBeenCalledWith('child', { daily_token_budget: 600 }));
    expect(api.manageAgentLifecycle).not.toHaveBeenCalled();
  });

  it('shows remaining budget and applies a child allocation percentage', async () => {
    const child = { ...agent('child', 'root', 1_000), spent_tokens_today: 250, budget_percent: 40 };
    render(AgentBudget, { props: { agent: child } });
    expect(screen.getByText('Remaining today').parentElement?.textContent).toContain('750');
    expect(screen.getByText('Budget share').parentElement?.textContent).toContain('40% of parent allowance');
    await fireEvent.input(screen.getByLabelText('Set parent allowance share (%)'), { target: { value: '30' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Set share' }));
    await waitFor(() => expect(api.manageAgentLifecycle).toHaveBeenCalledWith('child', {
      action: 'budget',
      reason: 'Owner set the token allocation as a share of the parent allowance.',
      budget_percent: 30
    }));
  });

  it('shows the server refusal instead of silently doing nothing', async () => {
    vi.mocked(api.manageAgentLifecycle).mockRejectedValue(
      new Error("Only an agent's parent or the owner may raise its token budget.")
    );
    render(AgentBudget, { props: { agent: agent('child', 'root', 1_000) } });
    await raise('500');
    expect((await screen.findByRole('alert')).textContent).toBe(
      "Only an agent's parent or the owner may raise its token budget."
    );
  });
});
