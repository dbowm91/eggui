<script lang="ts">
  import type { AgentTreeNode, OwnerLifecycleRequest } from '../../api';
  import AgentSlots from './AgentSlots.svelte';
  import MoveAgentDialog from './MoveAgentDialog.svelte';

  let { agent, tree, pending = false, onaction }: { agent: AgentTreeNode; tree: AgentTreeNode[]; pending?: boolean; onaction: (input: OwnerLifecycleRequest) => Promise<void> | void } = $props();
  let successorId = $state('');
  const allAgents = $derived(flatten(tree));
  const successors = $derived(allAgents.filter(node => node.id !== agent.id && node.state !== 'archived' && node.state !== 'deleted'));
  // A retired or archived agent can only come back; the actions the server
  // refuses for it (archive, repurpose, supersede, delete) would be dead
  // ends, so they are not offered.
  const retired = $derived(agent.state === 'archived' || agent.state === 'retired');
  function flatten(nodes: AgentTreeNode[]): AgentTreeNode[] { return nodes.flatMap(node => [node, ...flatten(node.children)]); }

  function confirmState(action: 'pause' | 'resume' | 'archive'): void {
    const retained = 'The agent record, memory folder, and notes are retained.';
    const messages = {
      pause: 'Pause ' + agent.name + '? Active slots are released. ' + retained,
      resume: 'Activate ' + agent.name + '? Its existing memory folder and notes are retained.',
      archive: 'Archive ' + agent.name + '? ' + retained
    };
    if (window.confirm(messages[action])) void onaction({ action: action === 'resume' ? 'activate' : action, reason: 'Owner action from the agent console.' });
  }
  function confirmRestore(): void {
    const message = agent.kind === 'main'
      ? 'Restore ' + agent.name + '? The bot returns to the sidebar and accepts work again. The agents it retired stay paused until you resume them.'
      : 'Restore ' + agent.name + '? It comes back with its memory folder and notes intact. The work items that were archived with it stay cancelled.';
    if (window.confirm(message)) void onaction({ action: 'restore', reason: 'Owner restored the agent from the console.' });
  }
  function repurpose(): void {
    const goal = window.prompt('New goal for ' + agent.name);
    if (!goal?.trim()) return;
    const message = 'Repurpose ' + agent.name + ' for “' + goal.trim() + '”? The current group is archived; its memory folder and notes are retained.';
    if (window.confirm(message)) void onaction({ action: 'repurpose', reason: 'Owner repurposed the agent from the console.', new_goal: goal.trim() });
  }
  function supersede(): void {
    const successor = successors.find(node => node.id === successorId);
    if (!successor) return;
    const message = 'Supersede ' + agent.name + ' with ' + successor.name + '? Its group is reassigned; its memory is retained read-only for audit and its notes remain available.';
    if (window.confirm(message)) void onaction({ action: 'supersede', reason: 'Owner superseded the agent from the console.', new_parent_agent_id: successor.id });
  }
  function deleteAgent(): void {
    const message = 'Delete ' + agent.name + ' and its subtree? The agent memory and notes are not retained after deletion.';
    if (window.confirm(message)) void onaction({ action: 'delete', reason: 'Owner deleted the agent from the console.' });
  }
</script>

<section class="agent-lifecycle" aria-labelledby="agent-lifecycle-heading">
  <h3 id="agent-lifecycle-heading">Lifecycle controls</h3>
  <p id="agent-retention-help">Destructive actions name the agent and explain whether its memory and notes are retained.</p>
  {#if retired}
    <p class="agent-retired-note">This agent is {agent.state}. Its memory folder, notes and history are kept, and restoring it brings it back into the hierarchy.</p>
  {/if}
  <div class="agent-lifecycle-actions" aria-describedby="agent-retention-help">
    <AgentSlots {agent} {tree} {pending} onpause={() => confirmState('pause')} onactivate={() => confirmState('resume')} />
    {#if retired}
      <button class="btn btn--primary" type="button" disabled={pending} onclick={confirmRestore}>Restore agent</button>
    {:else}
      <button class="btn btn--secondary" type="button" disabled={pending} onclick={() => confirmState('archive')}>Archive agent</button>
      <button class="btn btn--secondary" type="button" disabled={pending} onclick={repurpose}>Repurpose agent</button>
      <label for="agent-successor">Supersede with</label>
      <select id="agent-successor" bind:value={successorId}>
        <option value="">Choose a successor</option>
        {#each successors as successor (successor.id)}<option value={successor.id}>{successor.name}</option>{/each}
      </select>
      <button class="btn btn--secondary" type="button" disabled={!successorId || pending} onclick={supersede}>Supersede agent</button>
      <MoveAgentDialog {agent} {tree} onmove={(parentId, groupId) => onaction({ action: 'move', reason: 'Owner moved the agent from the console.', new_parent_agent_id: parentId, new_group_id: groupId ?? undefined })} />
      <button class="btn btn--secondary" type="button" disabled={pending} onclick={deleteAgent}>Delete agent</button>
    {/if}
  </div>
</section>

<style>
  .agent-lifecycle { margin-top: 1rem; padding-top: .75rem; border-top: 1px solid var(--border, #d5d5d5); }
  .agent-lifecycle h3 { margin: 0 0 .4rem; }
  .agent-lifecycle p { color: var(--muted); }
  .agent-retired-note { margin: .35rem 0 .5rem; }
  .agent-lifecycle-actions { display: flex; align-items: center; flex-wrap: wrap; gap: .6rem; }
  .agent-lifecycle-actions label { font-weight: 600; }
  .agent-lifecycle-actions select { min-height: 2.4rem; max-width: 16rem; }
</style>
