<script lang="ts">
  import { Globe2 } from '@lucide/svelte';
  import { app } from '../../app-state.svelte';
  import { citedSources } from '../../sources';

  let { content }: { content: string } = $props();
  const sources = $derived(citedSources(content, app.webEvidence));
</script>

{#if sources.length}
  <section class="message-sources" aria-label="Sources cited in this response">
    <p class="message-sources-label">
      <Globe2 class="icon-sm" aria-hidden="true" />
      <span>Sources</span>
      <span class="message-sources-count">{sources.length}</span>
    </p>
    <div class="source-pills">
      {#each sources as source (source.evidence.id)}
        <a
          class="source-pill"
          href={source.evidence.url}
          target="_blank"
          rel="noopener noreferrer"
          title={source.evidence.title}
        >
          <span class="source-favicon source-tone-{source.tone}" aria-hidden="true">{source.initial}</span>
          <span class="source-pill-copy">
            <span class="source-pill-title">{source.evidence.title}</span>
            <span class="source-pill-domain">{source.domain}</span>
          </span>
          <span class="source-pill-index" aria-hidden="true">{source.number}</span>
          <span class="sr-only">Source {source.number}</span>
        </a>
      {/each}
    </div>
  </section>
{/if}
