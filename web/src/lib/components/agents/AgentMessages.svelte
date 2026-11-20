<script lang="ts">
  import { agentMessages, type AgentMessageRecord } from '../../api';
  let { agentId, viewerAgentId }: { agentId: string; viewerAgentId: string } = $props();
  let messages = $state<AgentMessageRecord[]>([]);
  let loading = $state(true);
  let error = $state('');
  let unavailable = $state(false);

  $effect(() => {
    const id = agentId;
    const viewer = viewerAgentId;
    let current = true;
    loading = true;
    error = '';
    unavailable = false;
    void agentMessages(id, viewer).then(value => { if (current) messages = value; }).catch(cause => {
      if (!current) return;
      const detail = cause as Error & { status?: number; code?: string };
      unavailable = detail.status === 404 || detail.code === 'not_found' || /\b404\b/.test(detail.message ?? '');
      error = unavailable ? 'Agent messages are not available yet.' : cause instanceof Error ? cause.message : 'Messages could not be loaded.';
    }).finally(() => { if (current) loading = false; });
    return () => { current = false; };
  });
</script>

<section class="agent-messages" aria-labelledby="agent-messages-heading">
  <h3 id="agent-messages-heading">Messages and reports</h3>
  {#if loading}<p role="status">Loading messages…</p>
  {:else if error}<p role={unavailable ? 'status' : 'alert'}>{error}</p>
  {:else if messages.length}
    <ol>{#each messages as message (message.id)}
      <li><strong>{message.kind}</strong><p>{message.body}</p><small>{message.from_agent_id} → {message.to_agent_id} · {new Date(message.created_at_ms).toLocaleString()}</small></li>
    {/each}</ol>
  {:else}<p>No messages or reports.</p>{/if}
</section>

<style>
  .agent-messages { margin: .75rem 0; padding-top: .75rem; border-top: 1px solid var(--border, #d5d5d5); }
  .agent-messages ol { display: grid; gap: .65rem; padding-left: 1.3rem; }
  .agent-messages li p { margin: .25rem 0; white-space: pre-wrap; overflow-wrap: anywhere; }
  .agent-messages small { color: var(--muted); }
</style>
