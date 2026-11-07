<script lang="ts">
  import { BrainCircuit, ChevronRight } from '@lucide/svelte';

  let { text, streaming = false }: { text: string; streaming?: boolean } = $props();
</script>

<details class="reasoning-card" class:is-live={streaming} open={streaming}>
  <summary>
    <BrainCircuit class="icon-sm" aria-hidden="true" />
    <span>{streaming ? 'Thinking' : 'Show thinking'}</span>
    {#if streaming}
      <span class="thinking-pulse" aria-hidden="true"><i></i><i></i><i></i></span>
    {:else}
      <span class="reasoning-preview">{text.replace(/\s+/g, ' ').slice(0, 76)}{text.length > 76 ? '…' : ''}</span>
      <span class="reasoning-count" aria-hidden="true">{text.length.toLocaleString()} chars</span>
    {/if}
    <ChevronRight class="icon-sm reasoning-chevron" aria-hidden="true" />
  </summary>
  <div class="reasoning-body">{text}</div>
</details>
