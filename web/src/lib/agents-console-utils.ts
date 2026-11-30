import type { AgentTreeNode, OwnerQueueItem } from './api';

export type RootQueueRow = { rootAgentId: string; item: OwnerQueueItem };
export type MoveCheck = { allowed: true } | { allowed: false; reason: string };

export function orderAgentTree(nodes: AgentTreeNode[]): AgentTreeNode[] {
  return [...nodes]
    .sort((a, b) => a.name.localeCompare(b.name) || a.id.localeCompare(b.id))
    .map(node => ({ ...node, children: orderAgentTree(node.children) }));
}

export function flattenAgentTree(nodes: AgentTreeNode[]): AgentTreeNode[] {
  return nodes.flatMap(node => [node, ...flattenAgentTree(node.children)]);
}

export function statusBadgeLabel(node: AgentTreeNode): string {
  return node.superseded_by ? 'superseded' : node.state;
}

/**
 * The agents the owner can bring back.
 *
 * A retired bot and an archived agent keep their memory, notes and history;
 * only their state says they are gone. The list shows the top of every
 * retired subtree, because restoring the top brings back the agents that
 * were archived with it.
 */
export function restorableAgents(tree: AgentTreeNode[]): AgentTreeNode[] {
  const all = flattenAgentTree(tree);
  const byId = new Map(all.map(node => [node.id, node]));
  const retired = all.filter(node => node.state === 'retired' || node.state === 'archived');
  const retiredIds = new Set(retired.map(node => node.id));
  return retired.filter(node => {
    let parentId = node.parent_agent_id;
    while (parentId) {
      if (retiredIds.has(parentId)) return false;
      parentId = byId.get(parentId)?.parent_agent_id ?? null;
    }
    return true;
  });
}

export function agentBudgetSummary(node: AgentTreeNode): { allocated: number; spent: number; remaining: number; childrenAllocated: number } {
  const allocated = node.daily_token_budget;
  const spent = node.spent_tokens_today ?? 0;
  return {
    allocated,
    spent,
    remaining: Math.max(0, allocated - spent),
    childrenAllocated: node.children.reduce((total, child) => total + child.daily_token_budget, 0)
  };
}

/**
 * Kinds the queue page renders in their own dedicated section, so the decision
 * list must not repeat them.
 *
 * This is deliberately a deny-list, not an allow-list. An allow-list here hid
 * `agent_request` (so the capability grant and deny actions could never fire),
 * `memory_proposal_expiring`, and `quarantined_memory`, while carrying two
 * kinds the server never emits. The server's `owner_queue` query is the single
 * authority on what needs the owner; a new kind must reach the page, not
 * disappear from it.
 */
const dedicatedSectionKinds = new Set(['quarantined_memory']);

/**
 * The rows the console renders as owner decisions, in server order.
 *
 * One row per root, kind and id: the same item can legitimately be reported by
 * two roots, and only an exact repeat is dropped.
 */
export function queueDecisionRows(rows: RootQueueRow[]): RootQueueRow[] {
  const seen = new Set<string>();
  return rows.filter(row => {
    if (dedicatedSectionKinds.has(row.item.kind)) return false;
    const key = row.rootAgentId + ':' + row.item.kind + ':' + row.item.id;
    if (seen.has(key)) return false;
    seen.add(key);
    return true;
  });
}

/**
 * Everything the owner still has to decide.
 *
 * This counts every decision row, including work in review: a review item is
 * in the queue precisely because it needs an owner decision, and the server's
 * team brief treats it as the owner's need. Counting only blocked items and
 * root questions made the sidebar badge disagree with the page it links to.
 */
export function ownerAttentionCount(rows: RootQueueRow[]): number {
  return queueDecisionRows(rows).length;
}

function findPath(nodes: AgentTreeNode[], id: string, path: AgentTreeNode[] = []): AgentTreeNode[] | null {
  for (const node of nodes) {
    const next = [...path, node];
    if (node.id === id) return next;
    const found = findPath(node.children, id, next);
    if (found) return found;
  }
  return null;
}

/**
 * A pre-flight for the move dialog, never the authority.
 *
 * The store re-checks the cycle, the destination's state and the slot room of
 * every ancestor inside one transaction (`Store::move_agent`), and it also
 * checks the tool-set attenuation that this function cannot see because the
 * tree carries no tool lists. This exists to explain a refusal before the
 * owner submits, and a disagreement between the two must resolve in the
 * server's favour.
 */
export function canMoveAgent(agent: AgentTreeNode, destinationId: string, roots: AgentTreeNode[]): MoveCheck {
  if (destinationId === agent.id || flattenAgentTree([agent]).some(node => node.id === destinationId)) {
    return { allowed: false, reason: 'A parent cannot be moved into its own subtree.' };
  }
  const destinationPath = findPath(roots, destinationId);
  const destination = destinationPath ? destinationPath[destinationPath.length - 1] : undefined;
  if (!destination) return { allowed: false, reason: 'Choose a destination in this agent tree.' };
  if (destination.state !== 'active') return { allowed: false, reason: 'The destination parent must be active.' };
  if (destinationId === agent.parent_agent_id) return { allowed: true };
  if (agent.state === 'active') {
    const demand = agent.slot_budget + 1;
    const fullAncestor = destinationPath!.find(node => node.slots_available < demand);
    if (fullAncestor) return { allowed: false, reason: fullAncestor.id === destinationId
      ? 'The destination has no capacity for this agent and its slot budget.'
      : 'An ancestor of the destination has no capacity for this agent.' };
  }
  return { allowed: true };
}
