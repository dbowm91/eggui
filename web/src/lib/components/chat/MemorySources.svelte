<script lang="ts">
  import { Brain } from '@lucide/svelte';
  import type { MemorySourceRef } from '../../api';
  import {
    hasInheritedGlobalSources,
    hasSummarySources,
    isSummarySource,
    memorySourceKindLabel,
    memorySourceScopeLabel,
    summarySourceNote
  } from '../../memory';

  let { items, projectChat = false }: { items: MemorySourceRef[]; projectChat?: boolean } = $props();

  const memoryCount = $derived(items.filter(item => !isSummarySource(item)).length);
  const summaryCount = $derived(items.filter(isSummarySource).length);
  const countLabel = $derived([
    memoryCount ? `${memoryCount} ${memoryCount === 1 ? 'memory' : 'memories'}` : '',
    summaryCount ? `${summaryCount} ${summaryCount === 1 ? 'summary' : 'summaries'}` : ''
  ].filter(Boolean).join(' and '));
  const inheritedGlobal = $derived(projectChat && hasInheritedGlobalSources(items));
  const includesSummary = $derived(hasSummarySources(items));
</script>

{#if items.length}
  <details class="memory-disclosure">
    <summary>
      <Brain class="icon-sm" aria-hidden="true" />
      <span>Used {countLabel}</span>
      {#if inheritedGlobal}
        <span class="badge badge--accent" title="Eligible global memory was also included for this project chat.">Inherited global</span>
      {/if}
    </summary>
    <ul class="memory-disclosure-list">
      {#each items as item (item.id)}
        <li class:memory-disclosure-summary={isSummarySource(item)}>
          <span class="memory-disclosure-title">{item.title}</span>
          <span class="badge" class:badge--accent={isSummarySource(item)}>{memorySourceKindLabel(item)}</span>
          <span class="hint">{memorySourceScopeLabel(item)}</span>
        </li>
      {/each}
    </ul>
    <p class="hint">
      Memories are reference notes and may be stale or incomplete. Verify important details before relying on them.
    </p>
    {#if includesSummary}
      <p class="hint">{summarySourceNote}</p>
    {/if}
  </details>
{/if}
