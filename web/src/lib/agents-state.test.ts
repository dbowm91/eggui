import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('./api', async importOriginal => {
  const actual = await importOriginal<typeof import('./api')>();
  return { ...actual, agentTree: vi.fn(), getAgent: vi.fn(), getTaskGroup: vi.fn(), manageAgentLifecycle: vi.fn() };
});

import { agentTree, getAgent, getTaskGroup, manageAgentLifecycle, type TaskGroupDetail } from './api';
import { agentsState } from './agents-state.svelte';
import type { AgentTreeNode } from './api';

function node(id: string, name: string, depth: number, children: AgentTreeNode[] = []): AgentTreeNode {
  return {
    id, bot_id: depth === 0 ? 'bot-root' : null, kind: depth === 0 ? 'main' : 'lead',
    parent_agent_id: depth ? 'parent' : null, depth, lifetime: 'persistent', state: 'active',
    name, instructions: null, conversation_id: null, folder_id: null, workspace_id: null,
    model_connection_id: null, model_id: null, slot_budget: 4, daily_token_budget: 900, budget_percent: null, workspace_mode: 'share', tools: [], tools_mode: 'restricted',
    created_at_ms: 1, updated_at_ms: 3, retired_at_ms: null, archived_at_ms: null,
    superseded_by: null, slots_used: 2, slots_available: 2,
    active_group: { id: 'g1', title: 'Prepare release', state: 'active' },
    last_activity_at_ms: 3, children
  };
}

beforeEach(() => {
  agentsState.reset();
  vi.mocked(agentTree).mockReset().mockResolvedValue([]);
  vi.mocked(getAgent).mockReset();
  vi.mocked(getTaskGroup).mockReset();
  vi.mocked(manageAgentLifecycle).mockReset();
});

describe('agentsState', () => {
  it('loads arbitrary-depth tree nodes and slot fields', async () => {
    const subLead = node('sub-lead', 'Sub-lead', 2);
    const lead = node('lead', 'Lead', 1, [subLead]);
    vi.mocked(agentTree).mockResolvedValue([node('root', 'Root', 0, [lead])]);
    await agentsState.load();
    expect(agentsState.tree[0].children[0].children[0].name).toBe('Sub-lead');
    expect(agentsState.tree[0].slots_used).toBe(2);
    expect(agentsState.tree[0].slots_available).toBe(2);
    expect(agentsState.error).toBe('');
  });

  it('loads one agent detail and group list', async () => {
    const agent = node('lead', 'Lead', 1);
    vi.mocked(getAgent).mockResolvedValue({
      agent,
      groups: [{ id: 'g1', lead_agent_id: 'lead', parent_group_id: null, title: 'Group', goal: 'Goal', state: 'active', priority: 3, budget_tokens: 0, spent_tokens: 0, deadline_ms: null, repurposed_from_group_id: null, created_at_ms: 1, updated_at_ms: 2 }],
      workspace: { mode: 'share', id: null, title: null, state: null },
      tool_policy: { tools: [], removed: [] }, delegation_refusals: [],
    });
    await agentsState.load('lead');
    expect(agentsState.detail?.agent.id).toBe('lead');
    expect(agentsState.detail?.groups[0].title).toBe('Group');
    expect(agentTree).toHaveBeenCalledTimes(1);
  });

  it('keeps an empty tree distinct from a load error', async () => {
    vi.mocked(agentTree).mockResolvedValue([]);
    await agentsState.load();
    expect(agentsState.tree).toEqual([]);
    expect(agentsState.error).toBe('');
    vi.mocked(agentTree).mockRejectedValue(new Error('offline'));
    await agentsState.load();
    expect(agentsState.error).toBe('offline');
  });

  it('loads task-item details for the groups of one agent', async () => {
    const lead = node('lead', 'Lead', 1);
    const root = node('root', 'Root', 0, [lead]);
    const group = { id: 'g1', lead_agent_id: 'lead', parent_group_id: null, title: 'Group', goal: 'Goal', state: 'active' as const, priority: 1, budget_tokens: 100, spent_tokens: 0, deadline_ms: null, repurposed_from_group_id: null, created_at_ms: 1, updated_at_ms: 2 };
    const item = { id: 'item-1', group_id: 'g1', parent_item_id: null, title: 'Review result', goal: 'Goal', acceptance: 'Pass', state: 'review' as const, assignee_agent_id: 'producer', budget_tokens: 0, budget_percent: null, spent_tokens: 0, deadline_ms: null, result_json: null, verification: 'rejected' as const, verified_by_agent_id: null, blocked_reason: 'Retry required', attempts: 1, created_at_ms: 1, updated_at_ms: 2, verified_at_ms: null, waived_by_owner: false };
    const groupDetail: TaskGroupDetail = { group, items: [item], events: [], rollup: { total_items: 1, done_items: 0, blocked_items: 0, active_items: 0, spent_tokens: 0, budget_tokens: 100 } };
    vi.mocked(agentTree).mockResolvedValue([root]);
    vi.mocked(getAgent).mockResolvedValue({ agent: lead, groups: [group], workspace: { mode: 'share', id: null, title: null, state: null }, tool_policy: { tools: [], removed: [] }, delegation_refusals: [], });
    vi.mocked(getTaskGroup).mockResolvedValue(groupDetail);

    await agentsState.load('lead');

    expect(getTaskGroup).toHaveBeenCalledWith('g1');
    expect(agentsState.groupDetails[0].items[0].verification).toBe('rejected');
  });

  it('loads the tree without fetching work-item details for every group', async () => {
    const root = node('root', 'Root', 0, [node('lead', 'Lead', 1)]);
    vi.mocked(agentTree).mockResolvedValue([root]);

    await agentsState.load();

    expect(agentsState.tree[0].id).toBe('root');
    expect(getTaskGroup).not.toHaveBeenCalled();
  });

  it('rolls back an optimistic lifecycle change on a 409', async () => {
    const lead = node('lead', 'Lead', 1);
    vi.mocked(agentTree).mockResolvedValue([node('root', 'Root', 0, [lead])]);
    await agentsState.load();
    vi.mocked(manageAgentLifecycle).mockRejectedValueOnce(Object.assign(new Error('Conflict'), { status: 409 }));

    await agentsState.manageLifecycle('lead', { action: 'pause', reason: 'test' });

    expect(agentsState.tree[0].children[0].state).toBe('active');
    expect(agentsState.error).toBe('Conflict');
    expect(agentsState.actionPending).toBe(false);
  });
});
