<script lang="ts">
  import { ChevronRight, LoaderCircle } from '@lucide/svelte';
  import type { WorkEvent } from '../../api';
  import { formatDuration } from '../../format';

  let {
    durationMs = null,
    reasoning = '',
    reasoningTruncated = false,
    events = [],
    eventsTruncated = false,
    startedAt = null,
    finishedAt = null,
    streaming = false
  }: {
    durationMs?: number | null;
    reasoning?: string;
    reasoningTruncated?: boolean;
    events?: WorkEvent[];
    eventsTruncated?: boolean;
    startedAt?: number | null;
    finishedAt?: number | null;
    streaming?: boolean;
  } = $props();

  let now = $state(Date.now());
  let open = $state(false);

  $effect(() => {
    if (!streaming) return;
    now = Date.now();
    const timer = setInterval(() => { now = Date.now(); }, 1_000);
    return () => clearInterval(timer);
  });

  const elapsed = $derived(
    durationMs ?? Math.max(0, (finishedAt ?? (streaming ? now : startedAt ?? now)) - (startedAt ?? now))
  );
  const label = $derived(streaming ? `Working · ${formatDuration(elapsed)}` : `Worked for ${formatDuration(elapsed)}`);
  const hasDetails = $derived(Boolean(reasoning.trim()) || events.length > 0);
  const visibleReasoning = $derived(reasoning.trim());

  function cleanLabel(label: string): string {
    return label
      .replace(/^Deep research\s*·\s*/i, '')
      .replace(/^Research report\s*·\s*/i, '');
  }
</script>

{#if hasDetails}
  <details class="work-panel" class:is-live={streaming} bind:open>
    <summary>
      {#if streaming}
        <LoaderCircle class="icon-sm spin work-spinner" aria-hidden="true" />
      {/if}
      <span class="work-summary-label">{label}</span>
      <ChevronRight class="icon-sm work-chevron" aria-hidden="true" />
    </summary>
    <div class="work-body">
      {#if visibleReasoning}
        <section class="work-section" aria-label="Thinking">
          <p class="work-section-label">Thinking</p>
          <p class="work-reasoning" dir="auto">{visibleReasoning}{#if reasoningTruncated}…{/if}</p>
        </section>
      {/if}
      {#if events.length}
        <section class="work-section" aria-label="Steps">
          <p class="work-section-label">Steps</p>
          <ol class="work-events">
            {#each events as event, index (index)}
              <li>
                <time>{formatDuration(event.at_ms)}</time>
                <span>{cleanLabel(event.label)}</span>
              </li>
            {/each}
          </ol>
          {#if eventsTruncated}<p class="work-truncated">Additional steps are omitted.</p>{/if}
        </section>
      {/if}
    </div>
  </details>
{:else}
  <p class="work-panel work-panel--static" class:is-live={streaming}>
    {#if streaming}<LoaderCircle class="icon-sm spin work-spinner" aria-hidden="true" />{/if}
    <span class="work-summary-label">{label}</span>
  </p>
{/if}
