import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import type { AgentTreeNode } from '../../api';
vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return { ...actual, taskGroups: vi.fn().mockResolvedValue([]) };
});
import MoveAgentDialog from './MoveAgentDialog.svelte';

function node(id: string, name: string, parent: string | null, children: AgentTreeNode[] = [], available = 3): AgentTreeNode {
  return { id, bot_id: parent ? null : 'bot', kind: parent ? 'lead' : 'main', parent_agent_id: parent, depth: parent ? 1 : 0, lifetime: 'persistent', state: 'active', name, instructions: null, conversation_id: null, folder_id: null, workspace_id: null, model_connection_id: null, model_id: null, slot_budget: 0, daily_token_budget: 0, budget_percent: null, workspace_mode: 'share', tools: [], tools_mode: 'restricted', created_at_ms: 1, updated_at_ms: 1, retired_at_ms: null, archived_at_ms: null, superseded_by: null, slots_used: 0, slots_available: available, active_group: null, last_activity_at_ms: 0, children };
}

afterEach(() => cleanup());

describe('MoveAgentDialog', () => {
  it('disables a descendant destination that would create a cycle', async () => {
    const leaf = node('leaf', 'Leaf', 'lead');
    const lead = node('lead', 'Lead', 'root', [leaf]);
    const root = node('root', 'Root', null, [lead]);
    const onmove = vi.fn();
    render(MoveAgentDialog, { props: { agent: lead, tree: [root], onmove } });
    await fireEvent.click(screen.getByRole('button', { name: 'Move agent' }));
    expect(screen.getByRole('option', { name: /Leaf.*own subtree/ }).hasAttribute('disabled')).toBe(true);
    expect(screen.getByRole('button', { name: 'Confirm move' }).hasAttribute('disabled')).toBe(true);
    expect(onmove).not.toHaveBeenCalled();
  });

  it('disables a full destination before an active agent can be submitted', async () => {
    const agent = node('agent', 'Agent', 'root');
    const full = node('full', 'Full destination', 'root', [], 0);
    const root = node('root', 'Root', null, [agent, full], 4);
    const onmove = vi.fn();
    render(MoveAgentDialog, { props: { agent, tree: [root], onmove } });
    await fireEvent.click(screen.getByRole('button', { name: 'Move agent' }));
    expect(screen.getByRole('option', { name: /Full destination.*no capacity/ }).hasAttribute('disabled')).toBe(true);
    expect(screen.getByRole('button', { name: 'Confirm move' }).hasAttribute('disabled')).toBe(true);
    expect(onmove).not.toHaveBeenCalled();
  });
});
