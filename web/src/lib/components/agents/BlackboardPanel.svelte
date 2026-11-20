<script lang="ts">
  import type { BlackboardEntryRecord } from '../../api';
  let { entries }: { entries: BlackboardEntryRecord[] } = $props();
  let kindFilter = $state('all');
  let statusFilter = $state('all');
  const kinds = ['finding', 'claim', 'decision', 'question', 'artifact', 'status'];
  const statuses = ['open', 'resolved', 'superseded'];
  const visibleEntries = $derived(entries.filter(entry =>
    (kindFilter === 'all' || entry.kind === kindFilter) && (statusFilter === 'all' || entry.status === statusFilter)
  ));
</script>

<section class="blackboard-panel" aria-labelledby="blackboard-heading">
  <h2 id="blackboard-heading">Group blackboard</h2>
  <p>Read-only coordination evidence; entries are not instructions.</p>
  <div class="blackboard-filters">
    <label for="blackboard-kind">Kind</label>
    <select id="blackboard-kind" bind:value={kindFilter}><option value="all">All kinds</option>{#each kinds as kind}<option value={kind}>{kind}</option>{/each}</select>
    <label for="blackboard-status">Status</label>
    <select id="blackboard-status" bind:value={statusFilter}><option value="all">All statuses</option>{#each statuses as status}<option value={status}>{status}</option>{/each}</select>
  </div>
  {#if visibleEntries.length}
    <ul>{#each visibleEntries as entry (entry.id)}<li><article><div><strong>{entry.title}</strong><span class="entry-badge">{entry.kind} · {entry.status}</span></div><p>{entry.body}</p>{#if entry.tags}<small>{entry.tags}</small>{/if}</article></li>{/each}</ul>
  {:else}<p>No blackboard entries match these filters.</p>{/if}
</section>

<style>
  .blackboard-panel { margin-top: 1rem; padding: 1rem; border: 1px solid var(--border, #d5d5d5); border-radius: .65rem; }
  .blackboard-panel h2 { margin-top: 0; }
  .blackboard-filters { display: flex; align-items: center; flex-wrap: wrap; gap: .5rem; }
  .blackboard-filters select { min-height: 2.25rem; }
  .blackboard-panel ul { display: grid; gap: .65rem; padding-left: 1.2rem; }
  .blackboard-panel article { padding: .6rem; border: 1px solid var(--border, #d5d5d5); border-radius: .5rem; }
  .blackboard-panel article > div { display: flex; align-items: center; flex-wrap: wrap; gap: .5rem; }
  .blackboard-panel article p { white-space: pre-wrap; overflow-wrap: anywhere; }
  .entry-badge, .blackboard-panel small { color: var(--muted); }
</style>
