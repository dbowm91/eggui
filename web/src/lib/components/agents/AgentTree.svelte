<script lang="ts">
  import type { AgentTreeNode } from '../../api';
  import { formatTokenCount } from '../../bots-state.svelte';
  import { flattenAgentTree, orderAgentTree, statusBadgeLabel } from '../../agents-console-utils';

  let { roots, agentId = null, heading = 'Agent hierarchy' }: { roots: AgentTreeNode[]; agentId?: string | null; heading?: string } = $props();
  let collapsedIds = $state<string[]>([]);
  const ordered = $derived(orderAgentTree(roots));
  const allNodes = $derived(flattenAgentTree(ordered));

  function isCollapsed(id: string): boolean { return collapsedIds.includes(id); }
  function toggle(id: string): void {
    collapsedIds = isCollapsed(id) ? collapsedIds.filter(value => value !== id) : [...collapsedIds, id];
  }
  function onDisclosureKeydown(event: KeyboardEvent, node: AgentTreeNode): void {
    if (event.key === 'ArrowRight' && isCollapsed(node.id)) { event.preventDefault(); toggle(node.id); }
    if (event.key === 'ArrowLeft' && !isCollapsed(node.id)) { event.preventDefault(); toggle(node.id); }
  }
  function attention(node: AgentTreeNode): string[] {
    return node.blockers?.length ? node.blockers : node.state === 'blocked' ? ['Blocked'] : [];
  }
</script>

<section class="agent-tree-section" aria-labelledby="agent-tree-heading">
  <h2 id="agent-tree-heading">{heading}</h2>
  {#if allNodes.length}
    <ul class="agent-tree" aria-label="Agent hierarchy">
      {#each ordered as node (node.id)}
        {@render agentNode(node)}
      {/each}
    </ul>
  {:else}
    <p class="agents-muted">No agents in this tree.</p>
  {/if}
</section>

{#snippet agentNode(node: AgentTreeNode)}
  {@const status = statusBadgeLabel(node)}
  {@const blockers = attention(node)}
  <li class="agent-tree-node">
    <article class="agent-card">
      <div class="agent-card-heading">
        {#if node.children.length}
          <button class="agent-disclosure" type="button" aria-label={(isCollapsed(node.id) ? 'Expand ' : 'Collapse ') + node.name} aria-expanded={!isCollapsed(node.id)} aria-controls={'agent-children-' + node.id} onclick={() => toggle(node.id)} onkeydown={event => onDisclosureKeydown(event, node)}>
            <span aria-hidden="true">{isCollapsed(node.id) ? '▸' : '▾'}</span>
          </button>
        {/if}
        <a class="agent-link" href={'#/agents/' + encodeURIComponent(node.id)} aria-current={agentId === node.id ? 'page' : undefined}><strong>{node.name}</strong></a>
        <span class="agent-kind">{node.kind}</span>
        <span class="agent-state" data-state={status}>{status}</span>
      </div>
      <dl class="agent-metrics">
        <div><dt>Slots</dt><dd aria-label={node.slots_used + ' used; ' + node.slots_available + ' free'}>{node.slots_used} used of {node.slot_budget} · {node.slots_available} available</dd></div>
        <div><dt>Token spend</dt><dd>{formatTokenCount(node.spent_tokens_today ?? 0)} spent of <span>{formatTokenCount(node.daily_token_budget)}</span></dd></div>
        <div><dt>Active group</dt><dd>{node.active_group?.title ?? 'None'}</dd></div>
        <div><dt>Unread</dt><dd>{node.unread_count ?? 0}</dd></div>
        <div><dt>Blockers</dt><dd>{blockers.length ? blockers.join(', ') : 'None'}</dd></div>
      </dl>
    </article>
    {#if node.children.length && !isCollapsed(node.id)}
      <ul class="agent-children" id={'agent-children-' + node.id} aria-label={'Children of ' + node.name}>
        {#each orderAgentTree(node.children) as child (child.id)}
          {@render agentNode(child)}
        {/each}
      </ul>
    {/if}
  </li>
{/snippet}

<style>
  .agent-tree-section { margin: 1rem 0; padding: 1rem; border: 1px solid var(--border, #d5d5d5); border-radius: .75rem; }
  .agent-tree-section h2 { margin: 0 0 .75rem; }
  .agent-tree, .agent-children { margin: 0; padding: 0; list-style: none; }
  .agent-tree-node + .agent-tree-node { margin-top: .75rem; }
  .agent-card { padding: .9rem; border: 1px solid var(--border, #d5d5d5); border-radius: .65rem; background: var(--surface, transparent); }
  .agent-card-heading { display: flex; align-items: center; flex-wrap: wrap; gap: .65rem; }
  .agent-link { font-size: var(--fs-xl); }
  .agent-kind { color: var(--muted); text-transform: capitalize; }
  .agent-state { display: inline-block; padding: .15rem .5rem; border: 1px solid currentColor; border-radius: 999px; font-size: var(--fs-base); text-transform: capitalize; }
  .agent-state[data-state='active'] { color: var(--success, #26734d); }
  .agent-state[data-state='paused'] { color: var(--warning, #765200); }
  .agent-state[data-state='archived'], .agent-state[data-state='retired'], .agent-state[data-state='superseded'] { color: var(--muted); }
  .agent-disclosure { min-width: 2rem; min-height: 2rem; border: 1px solid var(--border, #d5d5d5); border-radius: .35rem; background: transparent; color: inherit; cursor: pointer; }
  .agent-disclosure:focus-visible { outline: 2px solid var(--focus, #2663eb); outline-offset: 2px; }
  .agent-metrics { display: grid; grid-template-columns: repeat(auto-fit, minmax(11rem, 1fr)); gap: .65rem 1rem; margin: .85rem 0 0; }
  .agent-metrics div { min-width: 0; }
  .agent-metrics dt { color: var(--muted); font-size: var(--fs-base); }
  .agent-metrics dd { margin: .15rem 0 0; overflow-wrap: anywhere; }
  .agent-children { margin: .65rem 0 0 1.25rem; padding-left: .9rem; border-left: 2px solid var(--border, #d5d5d5); }
  .agents-muted { color: var(--muted); }
  @media (max-width: 40rem) { .agent-children { margin-left: .5rem; padding-left: .5rem; } }
</style>
