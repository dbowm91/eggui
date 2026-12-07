<script lang="ts">
  import type { BotRecord } from '../../api';
  import { agentTree, latestRun } from '../../api';
  import DemonstrationCapturePanel from './DemonstrationCapturePanel.svelte';

  // Bots M030: the agent memory panel entry point for demonstration capture.
  // The capture never calls a model and never promotes the draft; the panel
  // only offers it and shows the outcome.
  let { bot }: { bot: BotRecord } = $props();

  let runId = $state<string | null>(null);
  let viewerAgentId = $state<string | null>(null);
  let loading = $state(false);
  let error = $state('');

  async function resolve() {
    loading = true;
    error = '';
    try {
      const roots = await agentTree();
      const viewer = roots.find(root => root.kind === 'main') ?? roots[0] ?? null;
      viewerAgentId = viewer?.id ?? null;
      const run = bot.conversation_id ? await latestRun(bot.conversation_id) : null;
      runId = run?.id ?? null;
    } catch (cause) {
      error = cause instanceof Error ? cause.message : 'The last run could not be read.';
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    // One lookup per bot. The component is only mounted when the memory panel
    // is open, so the request cost is paid only when the owner asks for it.
    void bot.id;
    void resolve();
  });
</script>

<div class="bot-demo-capture">
  {#if loading}
    <p class="hint">Looking for the last completed run…</p>
  {/if}
  {#if error}
    <p class="error-text" role="alert">{error}</p>
  {/if}
  <DemonstrationCapturePanel {runId} {viewerAgentId} />
</div>

<style>
  .bot-demo-capture {
    display: grid;
    gap: 6px;
    min-width: 0;
  }
</style>
