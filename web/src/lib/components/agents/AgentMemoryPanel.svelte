<script lang="ts">
  import { getAgentMemory, type AgentMemoryBundle } from '../../api';

  let { agentId, viewerAgentId, idPrefix = 'agent-memory' }: { agentId: string; viewerAgentId: string; idPrefix?: string } = $props();
  let memory = $state<AgentMemoryBundle | null>(null);
  let loading = $state(true);
  let error = $state('');

  $effect(() => {
    const subject = agentId;
    const viewer = viewerAgentId;
    let current = true;
    memory = null;
    loading = true;
    error = '';
    void getAgentMemory(subject, viewer).then(value => {
      if (current) memory = value;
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
</style>
