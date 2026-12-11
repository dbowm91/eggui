<script lang="ts">
  import { ChevronRight, LoaderCircle } from '@lucide/svelte';
  import type { ResearchBundlePart, WorkEvent } from '../../api';
  import ResearchBundleCard from './ResearchBundleCard.svelte';
  import { presentWorkEvents } from '../../coding-delegation';
  import { formatDuration } from '../../format';
  import { workEventsByAspect, type WorkAspectGroup } from '../../work-events';

  let {
    durationMs = null,
    reasoning = '',
    reasoningTruncated = false,
    events = [],
    eventsTruncated = false,
    startedAt = null,
    finishedAt = null,
    streaming = false,
    researchBundles = [],
    gaps = []
  }: {
    durationMs?: number | null;
    reasoning?: string;
    reasoningTruncated?: boolean;
    events?: WorkEvent[];
    eventsTruncated?: boolean;
    startedAt?: number | null;
    finishedAt?: number | null;
    streaming?: boolean;
    researchBundles?: ResearchBundlePart[];
    gaps?: string[];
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
  const hasRecordedDuration = $derived(durationMs !== null || startedAt !== null || finishedAt !== null);
  const label = $derived(streaming
    ? `Working · ${formatDuration(elapsed)}`
    : hasRecordedDuration ? `Worked for ${formatDuration(elapsed)}` : 'Worked');
  const presentation = $derived(presentWorkEvents(events));
  const hasResearchDetails = $derived(researchBundles.length > 0 || gaps.length > 0);
  const hasDetails = $derived(Boolean(reasoning.trim()) || presentation.events.length > 0 || hasResearchDetails);
  const visibleReasoning = $derived(reasoning.trim());
  const hasAspects = $derived(presentation.events.some(event => Boolean(event.aspect_id?.trim())));
  const groups = $derived(workEventsByAspect(presentation.events));
  const stepsTruncated = $derived(eventsTruncated || presentation.omitted > 0);

  function cleanLabel(label: string): string {
    return label
      .replace(/^Deep research\s*·\s*/i, '')
      .replace(/^Research report\s*·\s*/i, '');
  }

  function aspectLabel(aspect: string | null): string {
    if (!aspect) return 'Overall';
    const words = aspect.replace(/[_-]+/g, ' ').replace(/\s+/g, ' ').trim();
    return words ? words.charAt(0).toUpperCase() + words.slice(1) : 'Overall';
  }

  function groupElapsed(group: WorkAspectGroup): number {
    if (!group.events.length) return 0;
    return Math.max(0, group.events[group.events.length - 1].at_ms - group.events[0].at_ms);
  }

  function stepCount(count: number): string {
    return `${count} ${count === 1 ? 'step' : 'steps'}`;
  }
</script>

{#snippet eventList(items: WorkEvent[])}
  <ol class="work-events">
    {#each items as event, index (index)}
      <li
        class:is-coding={event.phase === 'coding'}
        class:is-workspace={event.phase === 'workspace'}
      >
        <time>{formatDuration(event.at_ms)}</time>
        {#if event.phase === 'coding'}<span class="work-phase">Coding</span>{/if}
        {#if event.phase === 'workspace'}<span class="work-phase">Workspace</span>{/if}
        <span>{cleanLabel(event.label)}</span>
      </li>
    {/each}
  </ol>
{/snippet}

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
          {#if hasAspects}
            <div class="work-aspects">
              {#each groups as group, index (index)}
                <section class="work-aspect" aria-label={aspectLabel(group.aspect)}>
                  <div class="work-aspect-heading">
                    <span class="work-aspect-label">{aspectLabel(group.aspect)}</span>
                    <span class="work-aspect-meta">
                      {stepCount(group.events.length)} · {formatDuration(groupElapsed(group))}
                    </span>
                  </div>
                  {@render eventList(group.events)}
                </section>
              {/each}
            </div>
          {:else}
            {@render eventList(presentation.events)}
          {/if}
          {#if stepsTruncated}<p class="work-truncated">Additional steps are omitted.</p>{/if}
        </section>
      {/if}
      {#if hasResearchDetails}
        <section class="work-section work-research-section" aria-label="Research and evidence">
          <p class="work-section-label">Research and evidence</p>
          {#if gaps.length}
            <div class="work-evidence-gaps" aria-label="Evidence gaps">
              <p class="work-subsection-label">Evidence gaps</p>
              <ul class="work-gap-list" dir="auto">
                {#each gaps as gap, index (index)}
                  <li>{gap}</li>
                {/each}
              </ul>
            </div>
          {/if}
          {#if researchBundles.length}
            <div class="work-research-bundles">
              {#each researchBundles as bundle, index (index)}
                <ResearchBundleCard {bundle} />
              {/each}
            </div>
          {/if}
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

<style>
  .work-aspects {
    display: grid;
    gap: 11px;
  }

  .work-aspect {
    display: grid;
    gap: 5px;
  }

  .work-aspect-heading {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 8px;
    border-bottom: 1px solid color-mix(in srgb, var(--border) 65%, transparent);
    padding-bottom: 3px;
  }

  .work-aspect-label {
    color: var(--text);
    font-size: var(--fs-sm);
    font-weight: 650;
    overflow-wrap: anywhere;
  }

  .work-aspect-meta {
    color: var(--faint);
    font: var(--fs-xs)/1.4 var(--font-mono);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .work-events li.is-coding,
  .work-events li.is-workspace {
    grid-template-columns: auto auto minmax(0, 1fr);
  }

  .work-phase {
    border: 1px solid color-mix(in srgb, var(--accent) 35%, var(--border));
    border-radius: 999px;
    padding: 0 6px;
    color: var(--accent-text);
    font-size: var(--fs-xs);
    font-weight: 650;
    letter-spacing: 0.02em;
    line-height: 1.6;
    white-space: nowrap;
  }

  .work-research-section {
    gap: 8px;
  }

  .work-evidence-gaps {
    display: grid;
    gap: 4px;
  }

  .work-subsection-label {
    margin: 0;
    color: var(--muted);
    font-size: var(--fs-sm);
    font-weight: 650;
  }

  .work-gap-list {
    display: grid;
    gap: 3px;
    margin: 0;
    padding-left: 16px;
    color: var(--muted);
    font-size: var(--fs-md);
    line-height: 1.45;
  }

  .work-gap-list li {
    overflow-wrap: anywhere;
  }

  .work-research-bundles {
    display: grid;
    gap: 9px;
  }
</style>
