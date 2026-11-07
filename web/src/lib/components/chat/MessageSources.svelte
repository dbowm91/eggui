<script lang="ts">
  import { app } from '../../app-state.svelte';
  import { citedSources, faviconUrl } from '../../sources';

  let { content }: { content: string } = $props();
  const sources = $derived(citedSources(content, app.webEvidence));
  const preview = $derived(sources.slice(0, 3));
</script>

{#if sources.length}
  <button class="source-bubble" type="button" title="View sources" onclick={() => app.openSources()}>
    <span class="source-bubble-icons" aria-hidden="true">
      {#each preview as source (source.evidence.id)}
        <img
          class="source-bubble-icon"
          src={faviconUrl(source.evidence.url)}
          alt=""
          loading="lazy"
          decoding="async"
        />
      {/each}
    </span>
    <span>Sources</span>
    <span class="sr-only">{sources.length} cited</span>
  </button>
{/if}
