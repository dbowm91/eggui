import { describe, expect, it } from 'vitest';
import type { AgentTreeNode, OwnerQueueItem } from './api';
import { agentBudgetSummary, canMoveAgent, orderAgentTree, ownerAttentionCount, queueDecisionRows, restorableAgents, statusBadgeLabel } from './agents-console-utils';

function node(id: string, name: string, parent: string | null = null, children: AgentTreeNode[] = [], slots = 2, state: AgentTreeNode['state'] = 'active'): AgentTreeNode {
  return {
    id, bot_id: parent ? null : 'bot', kind: parent ? 'lead' : 'main', parent_agent_id: parent, depth: parent ? 1 : 0,
    lifetime: 'persistent', state, name, instructions: null, conversation_id: null, folder_id: null, workspace_id: null,
    model_connection_id: null, model_id: null, slot_budget: 2, daily_token_budget: slots * 100, budget_percent: null, workspace_mode: 'share', tools: [], tools_mode: 'restricted', created_at_ms: 1,
    updated_at_ms: 1, retired_at_ms: null, archived_at_ms: null, superseded_by: null, slots_used: 0, slots_available: slots,
    active_group: null, last_activity_at_ms: 0, children
  };
}
function row(id: string, kind: string): { rootAgentId: string; item: OwnerQueueItem } {
  return { rootAgentId: 'root', item: { id, kind, group_id: null, group_title: null, item_id: null, agent_id: null, reason: '', created_at_ms: 1 } };
}

describe('agent console helpers', () => {
  it('orders each hierarchy level by name without flattening descendants', () => {
    const tree = orderAgentTree([node('z', 'Zed'), node('a', 'Ada', 'root', [node('kid-z', 'Zed'), node('kid-a', 'Ada')])]);
    expect(tree.map(item => item.name)).toEqual(['Ada', 'Zed']);
    expect(tree[0].children.map(item => item.name)).toEqual(['Ada', 'Zed']);
  });

  it('labels superseded agents and computes allocated, spent, remaining and child budgets', () => {
    const child = node('child', 'Child', 'root');
    const root = { ...node('root', 'Root', null, [child]), spent_tokens_today: 45, superseded_by: 'next' };
    expect(statusBadgeLabel(root)).toBe('superseded');
    expect(agentBudgetSummary(root)).toEqual({ allocated: 200, spent: 45, remaining: 155, childrenAllocated: 200 });
  });

  it('deduplicates owner decisions and keeps every kind the server emits', () => {
    // `agent_question` is a child question the server never puts in the owner
    // queue, so it cannot arrive here; if it did, dropping it is not this
    // function's job. Every other kind must survive.
    const rows = [
      row('q', 'root_question'), row('q', 'root_question'), row('b', 'work_blocked'),
      row('r', 'work_review'), row('req', 'agent_request'), row('m', 'memory_proposal'),
      row('e', 'memory_proposal_expiring'), row('mcp', 'mcp_review')
    ];
    expect(queueDecisionRows(rows).map(entry => entry.item.id)).toEqual(['q', 'b', 'r', 'req', 'm', 'e', 'mcp']);
  });

  it('counts every pending decision, including work in review', () => {
    // A review item is in the queue because it needs an owner decision, and the
    // server's team brief treats it as the owner's need. Excluding it made the
    // sidebar badge disagree with the page it links to.
    const rows = [row('q', 'root_question'), row('b', 'work_blocked'), row('r', 'work_review'), row('req', 'agent_request')];
    expect(ownerAttentionCount(rows)).toBe(4);
  });

  it('lists the top of a retired subtree once, not every archived agent inside it', () => {
    // Restoring the top brings the agents that were archived with it back, so
    // listing them separately would offer the owner the same restore twice.
    const archived = node('archived', 'Archived lead', 'root', [], 2, 'archived');
    const retiredRoot = node('root', 'Retired bot', null, [archived], 2, 'retired');
    expect(restorableAgents([retiredRoot]).map(entry => entry.id)).toEqual(['root']);
    expect(restorableAgents([node('solo', 'Solo', null, [], 2, 'archived')]).map(entry => entry.id)).toEqual(['solo']);
    expect(restorableAgents([node('live', 'Live', null, [], 2, 'active')])).toEqual([]);
  });

  it('leaves quarantined memory to its dedicated section', () => {
    const rows = [row('mem', 'quarantined_memory'), row('r', 'work_review')];
    expect(queueDecisionRows(rows).map(entry => entry.item.id)).toEqual(['r']);
  });

  it('keeps a capability request so the owner can grant or deny it', () => {
    const rows = [row('req', 'agent_request'), row('m', 'memory_proposal')];
    expect(queueDecisionRows(rows).map(entry => entry.item.id)).toEqual(['req', 'm']);
  });

  it('refuses cycle and a full move destination before submission', () => {
    const child = node('child', 'Child', 'root');
    const root = node('root', 'Root', null, [child], 4);
    expect(canMoveAgent(root, child.id, [root])).toEqual({ allowed: false, reason: 'A parent cannot be moved into its own subtree.' });
    const full = node('full', 'Full', 'root', [], 0);
    expect(canMoveAgent(child, full.id, [node('root', 'Root', null, [child, full], 4)]).allowed).toBe(false);
  });
});
