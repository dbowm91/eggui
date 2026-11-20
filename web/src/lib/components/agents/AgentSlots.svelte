<script lang="ts">
  import type { AgentTreeNode } from '../../api';
  let { agent, tree, pending = false, onactivate, onpause }: { agent: AgentTreeNode; tree: AgentTreeNode[]; pending?: boolean; onactivate: () => void; onpause: () => void } = $props();

  function pathTo(nodes: AgentTreeNode[], id: string, path: AgentTreeNode[] = []): AgentTreeNode[] | null {
    for (const node of nodes) {
      const next = [...path, node];
      if (node.id === id) return next;
      const found = pathTo(node.children, id, next);
      if (found) return found;
    }
    return null;
  }
  const activationReason = $derived.by(() => {
    if (agent.state !== 'paused') return '';
    const ancestors = pathTo(tree, agent.id)?.slice(0, -1) ?? [];
    const demand = agent.slot_budget + 1;
    const full = ancestors.find(node => node.slots_available < demand);
    return full ? 'Activation is blocked: ' + full.name + ' has only ' + full.slots_available + ' free slot(s); this subtree needs ' + demand + '.' : '';
  });
</script>

<section class="agent-slots" aria-labelledby="agent-slots-heading">
  <h3 id="agent-slots-heading">Slots</h3>
  <p><span class="slot-status" data-state={agent.state}>{agent.state}</span> · {agent.slots_used} used of {agent.slot_budget} · {agent.slots_available} available</p>
  {#if activationReason}<p class="slot-blocked" role="note">{activationReason}</p>{/if}
  {#if agent.state === 'paused'}
    <button class="btn btn--secondary" type="button" disabled={pending || Boolean(activationReason)} aria-describedby={activationReason ? 'slot-activation-reason' : undefined} onclick={onactivate}>Resume agent</button>
    {#if activationReason}<span id="slot-activation-reason" class="sr-only">{activationReason}</span>{/if}
  {:else if agent.state === 'active'}
    <button class="btn btn--secondary" type="button" disabled={pending} onclick={onpause}>Pause agent</button>
  {/if}
</section>

<style>
  .agent-slots { margin: .75rem 0; }
  .agent-slots h3 { margin-bottom: .35rem; }
  .slot-blocked { color: var(--warning, #765200); }
  .slot-status { text-transform: capitalize; }
</style>
