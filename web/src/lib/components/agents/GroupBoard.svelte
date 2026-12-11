<script lang="ts">
  import { agentTree, blackboardEntries, getTaskGroup, taskGroupArchive, type AgentTreeNode, type BlackboardEntryRecord, type TaskGroupDetail } from '../../api';
  import { flattenAgentTree } from '../../agents-console-utils';
  import BlackboardPanel from './BlackboardPanel.svelte';

  let { groupId }: { groupId: string | null } = $props();
  let detail = $state<TaskGroupDetail | null>(null);
  let tree = $state<AgentTreeNode[]>([]);
  let entries = $state<BlackboardEntryRecord[]>([]);
  let loading = $state(false);
  let error = $state('');
  let unavailable = $state(false);
  let archiveError = $state('');

  /** The archive is derived and read-only: it is a reading copy of the group,
   * never an import source. Only the full export bundle can be imported. */
  async function downloadArchive(format: 'md' | 'json'): Promise<void> {
    if (!groupId) return;
    archiveError = '';
    try {
      const body = await taskGroupArchive(groupId, format);
      const blob = new Blob([body], { type: format === 'md' ? 'text/markdown' : 'application/json' });
      const url = URL.createObjectURL(blob);
      const link = document.createElement('a');
      link.href = url;
      link.download = `task-group-${groupId}.${format}`;
      link.click();
      URL.revokeObjectURL(url);
    } catch (cause) {
      archiveError = cause instanceof Error ? cause.message : 'The group archive could not be downloaded.';
    }
  }

  $effect(() => {
    const id = groupId;
    let current = true;
    if (!id) { detail = null; entries = []; loading = false; error = ''; return () => { current = false; }; }
    loading = true;
    error = '';
    unavailable = false;
    void (async () => {
      try {
        const [group, agentTreeResult] = await Promise.all([getTaskGroup(id), agentTree()]);
        const leadId = group.group.lead_agent_id;
        const root = agentTreeResult.find(item => flattenAgentTree([item]).some(node => node.id === leadId));
        const viewer = root?.id ?? leadId;
        const board = await blackboardEntries(id, viewer);
        if (current) { detail = group; tree = agentTreeResult; entries = board; }
      } catch (cause) {
        if (!current) return;
        const issue = cause as Error & { status?: number; code?: string };
        unavailable = issue.status === 404 || issue.code === 'not_found' || /\b404\b/.test(issue.message ?? '');
        error = unavailable ? 'This group board or its blackboard is not available yet.' : cause instanceof Error ? cause.message : 'The group board could not be loaded.';
      } finally { if (current) loading = false; }
    })();
    return () => { current = false; };
  });

  function agentName(id: string | null, tree: AgentTreeNode[]): string {
    return id ? flattenAgentTree(tree).find(agent => agent.id === id)?.name ?? id : 'Unassigned';
  }
</script>

<main class="group-board" aria-labelledby="group-board-heading">
  <header><a href="#/agents">Agents</a> · <a href="#/queue">Owner queue</a><h1 id="group-board-heading">Group board</h1></header>
  {#if loading}<p role="status">Loading group board…</p>
  {:else if error}<section role={unavailable ? 'status' : 'alert'}><p>{error}</p></section>
  {:else if !groupId}<p>Select a task group from an agent detail page.</p>
  {:else if detail}
    <section class="group-summary" aria-labelledby="group-summary-heading">
      <h2 id="group-summary-heading">{detail.group.title}</h2>
      <p>{detail.group.goal}</p>
      <dl><div><dt>State</dt><dd>{detail.group.state}</dd></div><div><dt>Lead</dt><dd>{detail.group.lead_agent_id}</dd></div><div><dt>Cost</dt><dd>{detail.rollup.spent_tokens} spent of {detail.rollup.budget_tokens} tokens</dd></div><div><dt>Items</dt><dd>{detail.rollup.done_items} done · {detail.rollup.blocked_items} blocked · {detail.rollup.active_items} active</dd></div></dl>
    </section>
    <section aria-labelledby="group-archive-heading"><h2 id="group-archive-heading">Archive</h2>
      <p>A reading copy of this group: items, events, messages, notes, blackboard entries, results, evidence, verification and cost.</p>
      <div class="queue-actions"><button class="btn btn--secondary" type="button" onclick={() => void downloadArchive('md')}>Download Markdown</button><button class="btn btn--secondary" type="button" onclick={() => void downloadArchive('json')}>Download JSON</button></div>
      {#if archiveError}<p role="alert">{archiveError}</p>{/if}
    </section>
    <section aria-labelledby="group-items-heading"><h2 id="group-items-heading">Work items</h2>
      {#if detail.items.length}<ul class="group-items">{#each detail.items as item (item.id)}<li><article><div class="item-head"><strong>{item.title}</strong><span class="status-badge">{item.state}</span><span class="status-badge">{item.waived_by_owner ? 'waived' : item.verification}</span></div><p>{item.goal}</p><dl><div><dt>Assignee</dt><dd>{agentName(item.assignee_agent_id, tree)}</dd></div><div><dt>Cost</dt><dd>{item.spent_tokens} spent of {item.budget_tokens} tokens</dd></div><div><dt>Attempts</dt><dd>{item.attempts}</dd></div></dl>{#if item.blocked_reason}<p class="blocked-reason">Blocker: {item.blocked_reason}</p>{/if}{#if item.result_json}<details><summary>Verified result</summary><pre>{item.result_json}</pre></details>{/if}</article></li>{/each}</ul>
      {:else}<p>No work items in this group.</p>{/if}
    </section>
    <section aria-labelledby="group-events-heading"><h2 id="group-events-heading">Events</h2>
      {#if detail.events.length}<ol class="group-events">{#each detail.events as event (event.id)}<li><strong>{event.kind}</strong> · {event.body}<small>{new Date(event.created_at_ms).toLocaleString()}</small></li>{/each}</ol>
      {:else}<p>No events recorded.</p>{/if}
    </section>
    <BlackboardPanel {entries} />
  {/if}
</main>

<style>
  .group-board { width: min(100%, 70rem); margin: 0 auto; padding: 1.5rem clamp(1rem, 4vw, 3rem) 3rem; }
  .group-board header h1 { margin: .5rem 0 1rem; }
  .group-board section { margin: 1rem 0; padding: 1rem; border: 1px solid var(--border, #d5d5d5); border-radius: .75rem; }
  .group-board section h2 { margin-top: 0; }
  .group-board dl { display: flex; flex-wrap: wrap; gap: .5rem 1.5rem; }
  .group-board dt { color: var(--muted); font-size: var(--fs-base); }
  .group-board dd { margin: .1rem 0; }
  .group-items { display: grid; gap: .75rem; padding-left: 1.2rem; }
  .group-items article { padding: .8rem; border: 1px solid var(--border, #d5d5d5); border-radius: .6rem; }
  .item-head { display: flex; align-items: center; flex-wrap: wrap; gap: .5rem; }
  .status-badge { padding: .1rem .45rem; border: 1px solid currentColor; border-radius: 99px; font-size: var(--fs-base); }
  .blocked-reason { color: var(--warning, #765200); }
  .group-items pre { max-width: 100%; overflow: auto; white-space: pre-wrap; }
  .group-events { display: grid; gap: .5rem; padding-left: 1.4rem; }
  .group-events small { display: block; color: var(--muted); }
</style>
