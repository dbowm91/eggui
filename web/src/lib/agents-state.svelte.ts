import {
  agentTree,
  archiveAgent,
  getAgent,
  getTaskGroup,
  manageAgentLifecycle,
  ownerQueue,
  pauseAgent,
  resumeAgent,
  waiveTaskItem,
  type AgentDetail,
  type AgentTreeNode,
  type OwnerLifecycleRequest,
  type OwnerQueueItem,
  type TaskGroupDetail
} from './api';

export type RootQueueRow = { rootAgentId: string; item: OwnerQueueItem };

function rootForAgent(tree: AgentTreeNode[], agentId: string): string | null {
  for (const root of tree) {
    const pending = [root];
    while (pending.length) {
      const node = pending.pop()!;
      if (node.id === agentId) return root.id;
      pending.push(...node.children);
    }
  }
  return null;
}

function findAgent(nodes: AgentTreeNode[], id: string): AgentTreeNode | null {
  for (const node of nodes) {
    if (node.id === id) return node;
    const child = findAgent(node.children, id);
    if (child) return child;
  }
  return null;
}

function updateTree(nodes: AgentTreeNode[], id: string, update: (node: AgentTreeNode) => AgentTreeNode): AgentTreeNode[] {
  return nodes.map(node => node.id === id
    ? update({ ...node, children: updateTree(node.children, id, update) })
    : { ...node, children: updateTree(node.children, id, update) });
}

function removeTree(nodes: AgentTreeNode[], id: string): { nodes: AgentTreeNode[]; removed: AgentTreeNode | null } {
  let removed: AgentTreeNode | null = null;
  const next = nodes.flatMap(node => {
    if (node.id === id) { removed = node; return []; }
    const child = removeTree(node.children, id);
    if (child.removed) removed = child.removed;
    return [{ ...node, children: child.nodes }];
  });
  return { nodes: next, removed };
}

function insertTree(nodes: AgentTreeNode[], parentId: string, child: AgentTreeNode): AgentTreeNode[] {
  return nodes.map(node => node.id === parentId
    ? { ...node, children: [...node.children, child] }
    : { ...node, children: insertTree(node.children, parentId, child) });
}

function setDepth(nodes: AgentTreeNode[], depth: number, parentId: string | null): AgentTreeNode[] {
  return nodes.map(node => ({ ...node, depth, parent_agent_id: parentId, children: setDepth(node.children, depth + 1, node.id) }));
}

/** A002 tree/detail state; A004 fetches also ignore responses for an older route. */
class AgentsState {
  tree = $state<AgentTreeNode[]>([]);
  detail = $state<AgentDetail | null>(null);
  ownerQueueRows = $state<RootQueueRow[]>([]);
  groupDetails = $state<TaskGroupDetail[]>([]);
  loading = $state(false);
  actionPending = $state(false);
  error = $state('');
  currentAgentId: string | null = null;
  private requestVersion = 0;

  async load(agentId: string | null = null): Promise<void> {
    const version = ++this.requestVersion;
    this.currentAgentId = agentId;
    this.loading = this.tree.length === 0 && this.detail === null;
    this.error = '';
    if (agentId && this.detail?.agent.id !== agentId) {
      this.tree = [];
      this.detail = null;
      this.ownerQueueRows = [];
      this.groupDetails = [];
      this.loading = true;
    } else if (!agentId) {
      this.detail = null;
    }
    try {
      if (agentId) {
        const [detail, tree] = await Promise.all([getAgent(agentId), agentTree()]);
        const rootAgentId = rootForAgent(tree, agentId);
        const rows = rootAgentId ? await ownerQueue(rootAgentId) : [];
        const groupIds = new Set(detail.groups.map(group => group.id));
        for (const row of rows) if (row.group_id) groupIds.add(row.group_id);
        const groups = await Promise.all([...groupIds].map(id => getTaskGroup(id)));
        if (version === this.requestVersion) {
          this.detail = detail;
          this.tree = tree;
          this.ownerQueueRows = rows.map(item => ({ rootAgentId: rootAgentId!, item }));
          this.groupDetails = groups;
        }
      } else {
        const tree = await agentTree();
        if (version === this.requestVersion) this.tree = tree;
        const rows = (await Promise.all(tree.map(async root =>
          (await ownerQueue(root.id)).map(item => ({ rootAgentId: root.id, item }))
        ))).flat();
        const groupIds = new Set(rows.map(row => row.item.group_id).filter((id): id is string => Boolean(id)));
        const groups = await Promise.all([...groupIds].map(id => getTaskGroup(id)));
        if (version === this.requestVersion) {
          this.ownerQueueRows = rows;
          this.groupDetails = groups;
        }
      }
    } catch (cause) {
      if (version === this.requestVersion) {
        this.error = cause instanceof Error ? cause.message : 'Agents could not be loaded.';
      }
    } finally {
      if (version === this.requestVersion) this.loading = false;
    }
  }

  async transitionAgent(id: string, action: 'pause' | 'resume' | 'archive'): Promise<void> {
    await this.runAction(id, async () => {
      if (action === 'pause') await pauseAgent(id);
      else if (action === 'resume') await resumeAgent(id);
      else await archiveAgent(id);
    }, action);
  }

  /**
   * Bring a retired or archived agent back. The server is the authority for
   * what a restore means: a retired bot is re-enlisted, an archived agent and
   * the agents archived with it come back active.
   */
  async restoreAgent(id: string): Promise<void> {
    await this.runAction(
      id,
      () => manageAgentLifecycle(id, { action: 'restore', reason: 'Owner restored the agent from the console.' }),
      'restore'
    );
  }

  async manageLifecycle(id: string, input: OwnerLifecycleRequest): Promise<void> {
    await this.runAction(id, () => manageAgentLifecycle(id, input), input.action, input);
  }

  async waiveQueueItem(itemId: string): Promise<void> {
    await this.runAction(null, () => waiveTaskItem(itemId, 'Owner waived from the agent queue.'));
  }

  reset(): void {
    this.requestVersion += 1;
    this.tree = [];
    this.detail = null;
    this.ownerQueueRows = [];
    this.groupDetails = [];
    this.loading = false;
    this.actionPending = false;
    this.error = '';
    this.currentAgentId = null;
  }

  private optimisticLifecycle(id: string, action: OwnerLifecycleRequest['action'], input?: OwnerLifecycleRequest): void {
    if (action === 'delete') {
      this.tree = removeTree(this.tree, id).nodes;
    } else if (action === 'move' && input?.new_parent_agent_id) {
      const source = findAgent(this.tree, id);
      const cyclic = source && (source.id === input.new_parent_agent_id || findAgent(source.children, input.new_parent_agent_id) !== null);
      if (source && !cyclic) {
        const removed = removeTree(this.tree, id);
        if (removed.removed) {
          const moved = { ...removed.removed, parent_agent_id: input.new_parent_agent_id };
          this.tree = setDepth(insertTree(removed.nodes, input.new_parent_agent_id, moved), 0, null);
        }
      }
    } else if (action === 'supersede') {
      // Supersede pauses the lead and records its successor. It is its own
      // branch: the state table below has no supersede entry, so carrying it
      // in that ternary only produced an unreachable spread.
      const successor = input?.new_parent_agent_id ?? null;
      this.tree = updateTree(this.tree, id, node => ({ ...node, state: 'paused', superseded_by: successor }));
    } else {
      const state = action === 'pause' ? 'paused' : action === 'activate' || action === 'resume' || action === 'restore' ? 'active' : action === 'archive' ? 'archived' : null;
      if (state) this.tree = updateTree(this.tree, id, node => ({ ...node, state }));
    }
    if (this.detail) {
      if (action === 'delete' && this.detail.agent.id === id) this.detail = null;
      else {
        const current = findAgent(this.tree, this.detail.agent.id);
        if (current) this.detail = { ...this.detail, agent: current };
      }
    }
  }

  private async runAction(id: string | null, action: () => Promise<unknown>, lifecycle?: OwnerLifecycleRequest['action'], input?: OwnerLifecycleRequest): Promise<void> {
    const routeAgentId = this.currentAgentId;
    const previousTree = this.tree;
    const previousDetail = this.detail;
    this.actionPending = true;
    this.error = '';
    if (id && lifecycle) this.optimisticLifecycle(id, lifecycle, input);
    try {
      await action();
      if (routeAgentId === this.currentAgentId) await this.load(routeAgentId);
    } catch (cause) {
      this.tree = previousTree;
      this.detail = previousDetail;
      this.error = cause instanceof Error ? cause.message : 'The agent action could not be completed.';
    } finally {
      this.actionPending = false;
    }
  }
}

export const agentsState = new AgentsState();
