<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { agentsState } from '../../agents-state.svelte';
  import AgentDetail from './AgentDetail.svelte';
  import AgentMemoryPanel from './AgentMemoryPanel.svelte';
  import AgentTree from './AgentTree.svelte';
  import type { AgentTreeNode } from '../../api';
  import type { RootQueueRow } from '../../agents-state.svelte';
  import { formatAbsoluteTimestamp } from '../../format';
  import { flattenAgentTree, queueDecisionRows, restorableAgents } from '../../agents-console-utils';

  let { agentId = null }: { agentId?: string | null } = $props();
  $effect(() => {
    const id = agentId;
    untrack(() => void agentsState.load(id ?? null));
  });

  const roots = $derived(agentId && agentsState.detail ? [agentsState.detail.agent] : agentsState.tree);
  const detail = $derived(agentsState.detail);
  const memoryViewerId = $derived(detail ? rootFor(detail.agent.id) ?? detail.agent.id : '');
  const queueRows = $derived(queueDecisionRows(agentsState.ownerQueueRows));
  const restorable = $derived(restorableAgents(agentsState.tree));

  onMount(() => {
    const refresh = () => { if (document.visibilityState === 'visible') void agentsState.load(agentId ?? null); };
    const visibility = () => { if (document.visibilityState === 'visible') refresh(); };
    window.addEventListener('focus', refresh);
    document.addEventListener('visibilitychange', visibility);
    const timer = setInterval(refresh, 60_000);
    return () => {
      window.removeEventListener('focus', refresh);
      document.removeEventListener('visibilitychange', visibility);
      clearInterval(timer);
    };
  });

  function rootFor(id: string): string | null {
    return agentsState.tree.find(root => flattenAgentTree([root]).some(node => node.id === id))?.id ?? null;
  }
  function queueItemTitle(row: RootQueueRow): string {
    const group = agentsState.groupDetails.find(candidate => candidate.group.id === row.item.group_id);
    return group?.items.find(item => item.id === row.item.item_id)?.title ?? row.item.group_title ?? 'Owner request';
  }
  function rootName(rootAgentId: string): string {
    return agentsState.tree.find(node => node.id === rootAgentId)?.name ?? 'Root agent';
  }
</script>

<svelte:head>
  <meta name="description" content="Manage the local agent hierarchy, owner queue, lifecycle, and verified work." />
</svelte:head>

<main class="agents-page" aria-labelledby="agents-heading">
  <header class="agents-header">
    {#if agentId}<a class="agents-back" href="#/agents">All agents</a>{/if}
    <h1 id="agents-heading">{agentId ? detail?.agent.name ?? 'Agent' : 'Agents'}</h1>
    <p>The agent hierarchy, slot allocation, budgets, active work, and the agents you can bring back.</p>
  </header>

  {#if agentsState.error}
    <section class="agents-error" role="alert"><p>{agentsState.error}</p><button class="btn btn--secondary" type="button" onclick={() => void agentsState.load(agentId ?? null)}>Retry</button></section>
  {:else if agentsState.loading}
    <p class="agents-loading" role="status" aria-live="polite">Loading agents…</p>
  {:else if !agentId && roots.length === 0}
    <section class="agents-empty" aria-labelledby="agents-empty-heading"><h2 id="agents-empty-heading">No agents yet</h2><p>Create a bot to establish a root agent. Its agent tree will appear here.</p></section>
  {:else if agentId && !detail}
    <section class="agents-empty" aria-labelledby="agent-missing-heading"><h2 id="agent-missing-heading">Agent unavailable</h2><p>This agent may have been archived or removed.</p></section>
  {:else}
    {#if agentId && detail}
      <AgentDetail {detail} tree={agentsState.tree} viewerAgentId={memoryViewerId} />
      <section class="agent-groups" aria-labelledby="agent-groups-heading">
        <h2 id="agent-groups-heading">Task groups</h2>
        {#if detail.groups.length}
          <ul class="agent-group-list">
            {#each detail.groups as group (group.id)}
              {@const taskGroup = agentsState.groupDetails.find(candidate => candidate.group.id === group.id)}
              <li class="agent-group-card">
                <div class="agent-group-heading"><a href={'#/groups/' + encodeURIComponent(group.id)}><strong>{group.title}</strong></a><span class="agent-state" data-state={group.state}>{group.state}</span></div>
                <p>{group.goal}</p>
                {#if taskGroup?.items.length}<ul class="agent-task-items" aria-label={'Work items in ' + group.title}>{#each taskGroup.items as item (item.id)}<li><span>{item.title}</span><span class="verification-badge" data-verification={item.waived_by_owner ? 'waived' : item.verification}>{item.waived_by_owner ? 'waived' : item.verification}</span></li>{/each}</ul>{/if}
              </li>
            {/each}
          </ul>
        {:else}<p class="agents-muted">No task groups.</p>{/if}
      </section>
      <AgentMemoryPanel agentId={detail.agent.id} viewerAgentId={memoryViewerId} />
    {/if}
    <AgentTree {roots} {agentId} heading={agentId ? 'Children' : 'Agent hierarchy'} />
  {/if}

  {#if restorable.length}
    <section class="retired-agents" aria-labelledby="retired-agents-heading">
      <div class="owner-queue-title"><h2 id="retired-agents-heading">Retired agents</h2></div>
      <p class="agents-muted">A retired bot or an archived agent keeps its memory, notes and history. Restoring one brings it back into the hierarchy.</p>
      <ul class="retired-agent-list">
        {#each restorable as node (node.id)}
          <li class="retired-agent-row">
            <div class="retired-agent-copy">
              <div class="owner-queue-heading">
                <strong>{node.name}</strong>
                <span class="agent-kind">{node.kind === 'main' ? 'retired bot' : node.kind}</span>
                <span class="agent-state" data-state={node.state}>{node.state}</span>
              </div>
              <small>Root: {rootName(rootFor(node.id) ?? node.id)}</small>
            </div>
            <button class="btn btn--secondary" type="button" disabled={agentsState.actionPending} aria-label={'Restore ' + node.name} onclick={() => void agentsState.restoreAgent(node.id)}>Restore</button>
          </li>
        {/each}
      </ul>
    </section>
  {/if}

  {#if agentsState.tree.length > 0}
    <section class="owner-queue" aria-labelledby="owner-queue-heading">
      <div class="owner-queue-title"><h2 id="owner-queue-heading">Owner queue</h2><a href="#/queue">Open owner queue</a></div>
      {#if queueRows.length}
        <ul class="owner-queue-list">
          {#each queueRows as row (row.rootAgentId + ':' + row.item.kind + ':' + row.item.id)}
            {@const title = queueItemTitle(row)}
            <li class="owner-queue-row">
              <div class="owner-queue-copy">
                <div class="owner-queue-heading"><span class="queue-kind">{row.item.kind}</span><strong>{title}</strong></div>
                <p><span>Group:</span> {row.item.group_title ?? 'No task group'}</p>
                <p class="owner-queue-reason">{row.item.reason}</p>
                <small>Root: {rootName(row.rootAgentId)}</small>
                <time datetime={new Date(row.item.created_at_ms).toISOString()}>{formatAbsoluteTimestamp(row.item.created_at_ms)}</time>
              </div>
              {#if (row.item.kind === 'work_review' || row.item.kind === 'work_blocked') && row.item.item_id}
                <button class="btn btn--secondary" type="button" disabled={agentsState.actionPending} aria-label={'Waive ' + title} onclick={() => void agentsState.waiveQueueItem(row.item.item_id!)}>Waive</button>
              {/if}
            </li>
          {/each}
        </ul>
      {:else}<p class="agents-muted">No items need owner attention.</p>{/if}
    </section>
  {/if}
</main>

<style>
  .agents-page { width: min(100%, 70rem); margin: 0 auto; padding: 1.5rem clamp(1rem, 4vw, 3rem) 3rem; }
  .agents-header { margin-bottom: 1.5rem; }
  .agents-header h1 { margin: .25rem 0; }
  .agents-header p, .agents-muted { color: var(--muted); }
  .agents-back { display: inline-block; margin-bottom: .5rem; }
  .agents-empty, .agents-error, .agent-groups { margin: 1rem 0; padding: 1rem; border: 1px solid var(--border, #d5d5d5); border-radius: .75rem; }
  .agents-error { display: flex; align-items: center; justify-content: space-between; gap: 1rem; }
  .agents-loading { padding: 1rem; }
  .agent-groups h2 { margin: 0 0 .75rem; }
  .agent-group-list { margin: 0; padding: 0; list-style: none; }
  .agent-group-card { margin-top: .75rem; padding: .8rem; border: 1px solid var(--border, #d5d5d5); border-radius: .6rem; }
  .agent-group-heading { display: flex; align-items: center; gap: .5rem; flex-wrap: wrap; }
  .agent-group-heading .agent-state { display: inline-block; padding: .15rem .5rem; border: 1px solid currentColor; border-radius: 999px; font-size: .8rem; text-transform: capitalize; }
  .agent-group-card p { margin: .5rem 0 0; color: var(--muted); }
  .agent-task-items { margin: .75rem 0 0; padding-left: 1.25rem; }
  .agent-task-items li { display: flex; justify-content: space-between; align-items: center; gap: .75rem; padding: .35rem 0; }
  .verification-badge, .queue-kind { display: inline-block; padding: .15rem .5rem; border: 1px solid currentColor; border-radius: 999px; font-size: .8rem; text-transform: capitalize; }
  .owner-queue { margin: 1rem 0; padding: 1rem; border: 1px solid var(--border, #d5d5d5); border-radius: .75rem; }
  .retired-agents { margin: 1rem 0; padding: 1rem; border: 1px solid var(--border, #d5d5d5); border-radius: .75rem; }
  .retired-agents .agents-muted { margin: 0 0 .75rem; }
  .retired-agent-list { margin: 0; padding: 0; list-style: none; }
  .retired-agent-row { display: flex; align-items: center; justify-content: space-between; gap: 1rem; padding: .85rem 0; border-top: 1px solid var(--border, #d5d5d5); }
  .retired-agent-copy { min-width: 0; }
  .retired-agent-copy small { display: inline-block; margin-top: .35rem; color: var(--muted); }
  .agent-state { display: inline-block; padding: .15rem .5rem; border: 1px solid currentColor; border-radius: 999px; font-size: .8rem; text-transform: capitalize; }
  .agent-state[data-state='archived'], .agent-state[data-state='retired'] { color: var(--muted); }
  .owner-queue-title { display: flex; justify-content: space-between; align-items: center; gap: .75rem; }
  .owner-queue-title h2 { margin: 0 0 .75rem; }
  .owner-queue-list { margin: 0; padding: 0; list-style: none; }
  .owner-queue-row { display: flex; align-items: center; justify-content: space-between; gap: 1rem; padding: .85rem 0; border-top: 1px solid var(--border, #d5d5d5); }
  .owner-queue-copy { min-width: 0; }
  .owner-queue-heading { display: flex; flex-wrap: wrap; align-items: center; gap: .5rem; }
  .owner-queue-row p { margin: .35rem 0; overflow-wrap: anywhere; }
  .owner-queue-reason { color: var(--muted); }
  .owner-queue-row small, .owner-queue-row time { display: inline-block; margin: .35rem .75rem 0 0; color: var(--muted); }
  @media (max-width: 40rem) { .agents-error { align-items: flex-start; flex-direction: column; } .owner-queue-row { align-items: flex-start; flex-direction: column; } .retired-agent-row { align-items: flex-start; flex-direction: column; } }
</style>
