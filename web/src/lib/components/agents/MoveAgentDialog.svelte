<script lang="ts">
  import { taskGroups, type AgentTreeNode, type TaskGroupRecord } from '../../api';
  import { canMoveAgent, flattenAgentTree } from '../../agents-console-utils';

  let { agent, tree, onmove }: { agent: AgentTreeNode; tree: AgentTreeNode[]; onmove: (parentId: string, groupId: string | null) => Promise<void> | void } = $props();
  let open = $state(false);
  let selectedParentId = $state('');
  let selectedGroupId = $state('');
  let groups = $state<TaskGroupRecord[]>([]);
  let loadingGroups = $state(false);
  let pending = $state(false);
  let error = $state('');
  const agents = $derived(flattenAgentTree(tree));
  const check = $derived(selectedParentId ? canMoveAgent(agent, selectedParentId, tree) : { allowed: false as const, reason: 'Choose a destination parent.' });

  $effect(() => {
    const id = selectedParentId;
    let current = true;
    groups = [];
    selectedGroupId = '';
    if (!id) return () => { current = false; };
    loadingGroups = true;
    void taskGroups(id).then(value => { if (current) groups = value; }).catch(cause => {
      if (current) error = cause instanceof Error ? cause.message : 'Destination groups could not be loaded.';
    }).finally(() => { if (current) loadingGroups = false; });
    return () => { current = false; };
  });

  async function submit(): Promise<void> {
    if (!selectedParentId || !check.allowed || pending) return;
    pending = true;
    error = '';
    try {
      await onmove(selectedParentId, selectedGroupId || null);
      open = false;
    } catch (cause) { error = cause instanceof Error ? cause.message : 'The agent could not be moved.'; }
    finally { pending = false; }
  }
</script>

<button class="btn btn--secondary" type="button" onclick={() => { open = true; selectedParentId = ''; error = ''; }}>Move agent</button>
{#if open}
  <div class="move-backdrop">
    <dialog class="move-dialog" open aria-labelledby="move-agent-heading" aria-describedby="move-agent-retention">
      <h3 id="move-agent-heading">Move {agent.name}</h3>
      <p id="move-agent-retention">Memory and notes travel with this agent. A cycle or a full ancestor is refused before the move is submitted.</p>
      <label for="move-destination">Destination parent</label>
      <select id="move-destination" bind:value={selectedParentId}>
        <option value="">Choose a parent</option>
        {#each agents as destination (destination.id)}
          {@const result = canMoveAgent(agent, destination.id, tree)}
          <option value={destination.id} disabled={!result.allowed}>{destination.name}{result.allowed ? '' : ' — ' + result.reason}</option>
        {/each}
      </select>
      {#if selectedParentId && !check.allowed}<p class="move-error" role="alert">{check.reason}</p>{/if}
      {#if selectedParentId && check.allowed}
        <label for="move-group">Destination group (optional)</label>
        <select id="move-group" bind:value={selectedGroupId} disabled={loadingGroups}>
          <option value="">No group</option>
          {#each groups as group (group.id)}<option value={group.id}>{group.title}</option>{/each}
        </select>
        {#if loadingGroups}<p role="status">Loading destination groups…</p>{/if}
      {/if}
      {#if error}<p role="alert">{error}</p>{/if}
      <div class="move-actions">
        <button class="btn btn--secondary" type="button" onclick={() => (open = false)}>Cancel</button>
        <button class="btn btn--primary" type="button" disabled={!check.allowed || pending || loadingGroups} onclick={() => void submit()}>Confirm move</button>
      </div>
    </dialog>
  </div>
{/if}

<style>
  .move-backdrop { position: fixed; inset: 0; z-index: 1000; display: grid; place-items: center; padding: 1rem; background: rgb(0 0 0 / 45%); }
  .move-dialog { width: min(100%, 32rem); padding: 1.25rem; border: 1px solid var(--border, #d5d5d5); border-radius: .75rem; background: var(--bg, white); color: var(--text, #111); box-shadow: 0 1rem 3rem rgb(0 0 0 / 25%); }
  .move-dialog h3 { margin-top: 0; }
  .move-dialog label { display: block; margin: .8rem 0 .25rem; font-weight: 600; }
  .move-dialog select { width: 100%; min-height: 2.5rem; }
  .move-error { color: var(--danger, #9a2929); }
  .move-actions { display: flex; justify-content: flex-end; gap: .5rem; margin-top: 1rem; }
</style>
