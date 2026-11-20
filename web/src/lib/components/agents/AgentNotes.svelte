<script lang="ts">
  import { createAgentNote, agentNotes, type AgentNoteRecord, type AgentTreeNode } from '../../api';
  let { agent, viewerAgentId }: { agent: AgentTreeNode; viewerAgentId: string } = $props();
  let notes = $state<AgentNoteRecord[]>([]);
  let loading = $state(true);
  let pending = $state(false);
  let error = $state('');
  let body = $state('');

  $effect(() => {
    const subjectId = agent.id;
    const viewerId = viewerAgentId;
    let current = true;
    notes = [];
    error = '';
    if (subjectId === viewerId) { loading = false; return () => { current = false; }; }
    loading = true;
    void agentNotes(subjectId, viewerId).then(value => { if (current) notes = value; }).catch(cause => {
      if (current) error = cause instanceof Error && /\b404\b/.test(cause.message) ? 'Agent notes are not available yet.' : cause instanceof Error ? cause.message : 'Agent notes could not be loaded.';
    }).finally(() => { if (current) loading = false; });
    return () => { current = false; };
  });

  async function addNote(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    const text = body.trim();
    if (!text || pending || agent.id === viewerAgentId) return;
    pending = true;
    error = '';
    try {
      await createAgentNote(agent.id, { author_agent_id: viewerAgentId, body: text });
      body = '';
      notes = await agentNotes(agent.id, viewerAgentId);
    } catch (cause) { error = cause instanceof Error ? cause.message : 'The note could not be saved.'; }
    finally { pending = false; }
  }
</script>

<section class="agent-notes" aria-labelledby="agent-notes-heading">
  <h3 id="agent-notes-heading">Lead notes</h3>
  {#if agent.id === viewerAgentId}
    <p class="notes-hidden">Notes are hidden from their subject.</p>
  {:else if loading}
    <p role="status">Loading notes…</p>
  {:else if error}
    <p role="alert">{error}</p>
  {:else if notes.length}
    <ul>{#each notes as note (note.id)}<li><p>{note.body}</p>{#if note.tags}<small>{note.tags}</small>{/if}</li>{/each}</ul>
  {:else}
    <p>No notes are visible to this viewer.</p>
  {/if}
  {#if agent.id !== viewerAgentId}
    <form onsubmit={addNote}>
      <label for="agent-note-body">Add a note</label>
      <textarea id="agent-note-body" bind:value={body} maxlength="4000" required></textarea>
      <button class="btn btn--secondary" type="submit" disabled={pending || !body.trim()}>Save note</button>
    </form>
  {/if}
</section>

<style>
  .agent-notes { margin: .75rem 0; padding-top: .75rem; border-top: 1px solid var(--border, #d5d5d5); }
  .agent-notes ul { padding-left: 1.2rem; }
  .agent-notes li p { margin: .3rem 0; white-space: pre-wrap; }
  .agent-notes small, .notes-hidden { color: var(--muted); }
  .agent-notes form { display: grid; justify-items: start; gap: .4rem; margin-top: .75rem; }
  .agent-notes textarea { width: 100%; min-height: 5rem; }
</style>
