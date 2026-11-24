<script lang="ts">
  import { getAgentMemory, getAgentPlaybooks, type AgentMemoryBundle, type AgentPlaybook } from '../../api';

  let { agentId, viewerAgentId, idPrefix = 'agent-memory' }: { agentId: string; viewerAgentId: string; idPrefix?: string } = $props();
  let memory = $state<AgentMemoryBundle | null>(null);
  let playbooks = $state<AgentPlaybook[]>([]);
  let playbookView = $state<'current' | 'history' | 'all'>('current');
  let visiblePlaybooks = $derived(playbooks.filter(item => playbookView === 'all' || (playbookView === 'history' ? ['retired', 'superseded'].includes(item.status) : ['draft', 'active'].includes(item.status))));
  let loading = $state(true);
  let error = $state('');

  $effect(() => {
    const subject = agentId;
    const viewer = viewerAgentId;
    let current = true;
    memory = null;
    playbooks = [];
    loading = true;
    error = '';
    void Promise.all([getAgentMemory(subject, viewer), getAgentPlaybooks(subject, viewer)]).then(([value, rows]) => {
      if (current) { memory = value; playbooks = rows; }
    }).catch(cause => {
      if (current) error = cause instanceof Error ? cause.message : 'Agent memory could not be loaded.';
    }).finally(() => {
      if (current) loading = false;
    });
    return () => { current = false; };
  });
</script>

<section class="agent-memory" aria-labelledby={idPrefix + '-heading'}>
  <h2 id={idPrefix + '-heading'}>Agent memory</h2>
  {#if loading}
    <p role="status">Loading memory…</p>
  {:else if error}
    <p role="alert">{error}</p>
  {:else if memory}
    <p class="memory-scope">Scope: {memory.folder_id ? 'this agent’s folder' : 'none'} · {memory.read_only ? 'read-only' : 'persistent'}</p>
    <section class="memory-group" aria-labelledby={idPrefix + '-items-heading'}>
      <h3 id={idPrefix + '-items-heading'}>Items</h3>
      {#if memory.memories.length}
        <ul>{#each memory.memories as item (item.id)}<li><strong>{item.title}</strong><p>{item.content}</p></li>{/each}</ul>
      {:else}<p class="memory-empty">No memory items.</p>{/if}
    </section>
    <section class="memory-group" aria-labelledby={idPrefix + '-episodes-heading'}>
      <h3 id={idPrefix + '-episodes-heading'}>Episodes</h3>
      {#if memory.episodes.length}
        <ul>{#each memory.episodes as episode (episode.id)}<li><strong>{episode.title}</strong><span>{episode.source}</span><p>{episode.summary}</p></li>{/each}</ul>
      {:else}<p class="memory-empty">No memory episodes.</p>{/if}
    </section>
    <section class="memory-group" aria-labelledby={idPrefix + '-summaries-heading'}>
      <h3 id={idPrefix + '-summaries-heading'}>Summary nodes</h3>
      {#if memory.nodes.length}
        <ul>{#each memory.nodes as node (node.id)}<li><strong>{node.title}</strong><span>Level {node.level} · v{node.version}</span><p>{node.summary}</p></li>{/each}</ul>
      {:else}<p class="memory-empty">No summary nodes.</p>{/if}
    </section>
    <section class="memory-group" aria-labelledby={idPrefix + '-playbooks-heading'}>
      <h3 id={idPrefix + '-playbooks-heading'}>Playbooks</h3>
      <p class="memory-empty">Text-only reference data. Procedures may be stale and never grant tools or permissions.</p>
      <label class="playbook-filter" for={idPrefix + '-playbook-filter'}>Show
        <select id={idPrefix + '-playbook-filter'} bind:value={playbookView}>
          <option value="current">Active and drafts</option>
          <option value="history">Retired and superseded</option>
          <option value="all">All statuses</option>
        </select>
      </label>
      {#if visiblePlaybooks.length}
        <ul>{#each visiblePlaybooks as playbook (playbook.id)}
          {@const mappedSteps = playbook.steps.filter((_, index) => playbook.evidence.some(item => item.step === index)).length}
          {@const firstMissingStep = playbook.steps.findIndex((_, index) => !playbook.evidence.some(item => item.step === index))}
          {@const needsStepEvidence = playbook.status === 'draft' && !playbook.evidence.some(item => item.step !== null && item.step !== undefined)}
          <li class="playbook-card">
            <strong>{playbook.name}</strong> <span>v{playbook.version} · {playbook.status}</span>
            <p>{playbook.goal}</p>
            <p>{mappedSteps} of {playbook.steps.length} steps have stored evidence.</p>
            {#if firstMissingStep >= 0}<p>First missing step {firstMissingStep + 1}: {playbook.steps[firstMissingStep]}</p>{/if}
            {#if needsStepEvidence}<p class="playbook-draft">Needs per-step evidence.</p>{/if}
            {#if playbook.status === 'draft'}<p class="playbook-draft">Not yet admitted — not available for retrieval.</p>{/if}
            <p>Successes: {playbook.success_count} · Failures: {playbook.failure_count} · Last verified: {playbook.last_verified_at_ms ?? 'Never'}</p>
            {#if playbook.evidence.length}<p>Evidence: {playbook.evidence.map(item => item.kind + ':' + item.id).join(', ')}</p>{/if}
            {#if Object.keys(playbook.replay_result ?? {}).length}<details><summary>Replay result</summary><pre>{JSON.stringify(playbook.replay_result, null, 2)}</pre></details>{:else}<p class="memory-empty">No replay result.</p>{/if}
          </li>
        {/each}</ul>
      {:else}<p class="memory-empty">No playbooks in this view.</p>{/if}
    </section>
  {/if}
</section>

<style>
  .agent-memory { margin: 1rem 0; padding: 1rem; border: 1px solid var(--border, #d5d5d5); border-radius: .75rem; }
  .agent-memory h2 { margin-top: 0; }
  .memory-group + .memory-group { margin-top: 1rem; padding-top: .75rem; border-top: 1px solid var(--border, #d5d5d5); }
  .memory-group h3 { margin: 0; }
  .agent-memory ul { display: grid; gap: .65rem; padding-left: 1.2rem; }
  .agent-memory li p { margin: .25rem 0; overflow-wrap: anywhere; }
  .agent-memory li span, .memory-scope, .memory-empty { color: var(--muted); }
  .playbook-filter { display: flex; align-items: center; gap: .5rem; margin: .75rem 0; }
  .playbook-card { padding: .65rem; border: 1px solid var(--border, #d5d5d5); border-radius: .5rem; }
  .playbook-card pre { white-space: pre-wrap; overflow-wrap: anywhere; }
  .playbook-draft { font-weight: 600; }
</style>
