<script lang="ts">
  import { onMount } from 'svelte';
  import {
    MAX_PIE_SLICES,
    appLocale,
    buildChartModel,
    chartAriaLabel,
    formatChartNumber,
    type ChartSpec
  } from '../../chart-spec';
  import { arcPath, chartUid, clamp } from '../../chart-geometry';
  import ChartSwatch from './ChartSwatch.svelte';

  let { spec, locale = appLocale() }: { spec: ChartSpec; locale?: string } = $props();

  const height = 260;
  const uid = chartUid();

  let container: HTMLDivElement;
  let width = $state(420);
  let active = $state<number | null>(null);
  let hover = $state<number | null>(null);
  let hidden = $state<Set<number>>(new Set());
  let announcement = $state('');

  const model = $derived(buildChartModel(spec, locale));
  const ariaLabel = $derived(chartAriaLabel(spec, locale));
  const donut = $derived(spec.type === 'donut');

  type Entry = {
    label: string;
    value: number;
    count: number;
    colorIndex: number;
  };
  type Slice = Entry & { start: number; end: number };

  const entries = $derived.by<Entry[]>(() => {
    const series = model.series[0];
    if (!series) return [];
    const candidates = model.categories.map((category, index) => ({
      label: category.label,
      value: series.values[index] ?? 0,
      count: 1
    }));
    const positive = candidates.filter(entry => entry.value > 0);
    if (!positive.length) return [];

    const capped = positive.length > MAX_PIE_SLICES
      ? [
          ...positive.slice(0, MAX_PIE_SLICES - 1),
          {
            label: 'Other',
            value: positive.slice(MAX_PIE_SLICES - 1).reduce((sum, entry) => sum + entry.value, 0),
            count: positive.length - (MAX_PIE_SLICES - 1)
          }
        ]
      : positive;
    return capped.map((entry, index) => ({ ...entry, colorIndex: index }));
  });

  const visibleEntries = $derived(
    entries
      .map((entry, index) => ({ ...entry, index }))
      .filter(entry => !hidden.has(entry.index))
  );

  const total = $derived(visibleEntries.reduce((sum, entry) => sum + entry.value, 0));

  const slices = $derived.by<Slice[]>(() => {
    if (total <= 0) return [];
    let cursor = -Math.PI / 2;
    return visibleEntries.map(entry => {
      const angle = (entry.value / total) * Math.PI * 2;
      const slice: Slice = { ...entry, start: cursor, end: cursor + angle };
      cursor += angle;
      return slice;
    });
  });

  const series = $derived(model.series[0] ?? null);

  const geometry = $derived.by(() => {
    const outer = Math.max(40, Math.min(width, height) / 2 - 14);
    return {
      cx: width / 2,
      cy: height / 2,
      outer,
      inner: donut ? outer * 0.56 : 0
    };
  });

  function slicePath(slice: Slice): string {
    const gap = slices.length > 1 ? Math.min(0.018, (slice.end - slice.start) / 6) : 0;
    return arcPath(
      geometry.cx,
      geometry.cy,
      geometry.outer,
      geometry.inner,
      slice.start + gap,
      slice.end - gap
    );
  }

  function sliceCenter(slice: Slice): { x: number; y: number } {
    const angle = (slice.start + slice.end) / 2;
    const radius = donut ? (geometry.outer + geometry.inner) / 2 : geometry.outer * 0.65;
    return {
      x: geometry.cx + Math.cos(angle) * radius,
      y: geometry.cy + Math.sin(angle) * radius
    };
  }

  function describeSlice(index: number): string {
    const slice = slices[index];
    if (!slice) return '';
    const formatted = formatChartNumber(slice.value, series?.format ?? null, locale, spec.options.currency);
    const share = total > 0 ? formatChartNumber(slice.value / total, 'percent', locale) : '';
    return `${slice.label}: ${formatted}${share ? `, ${share}` : ''}.`;
  }

  function handleFocus() {
    if (active === null && slices.length) {
      active = 0;
      announcement = describeSlice(0);
    }
  }

  function handleBlur() {
    active = null;
    announcement = '';
  }

  function handleKeydown(event: KeyboardEvent) {
    if (!slices.length) return;
    if (event.key === 'ArrowRight' || event.key === 'ArrowDown') {
      event.preventDefault();
      active = clamp((active ?? -1) + 1, 0, slices.length - 1);
    } else if (event.key === 'ArrowLeft' || event.key === 'ArrowUp') {
      event.preventDefault();
      active = clamp((active ?? slices.length) - 1, 0, slices.length - 1);
    } else if (event.key === 'Home') {
      event.preventDefault();
      active = 0;
    } else if (event.key === 'End') {
      event.preventDefault();
      active = slices.length - 1;
    } else if (event.key === 'Escape') {
      active = null;
      announcement = '';
      return;
    } else {
      return;
    }
    if (active !== null) announcement = describeSlice(active);
  }

  function toggleSlice(index: number) {
    const next = new Set(hidden);
    if (next.has(index)) next.delete(index);
    else next.add(index);
    hidden = next;
    active = null;
    hover = null;
    announcement = visibleEntries.length === 0 ? 'All slices are hidden.' : '';
  }

  const tipIndex = $derived(active ?? hover);
  const tip = $derived.by(() => {
    const index = tipIndex;
    if (index === null || !slices[index]) return null;
    const slice = slices[index];
    const center = sliceCenter(slice);
    const lines = [
      slice.label,
      formatChartNumber(slice.value, series?.format ?? null, locale, spec.options.currency),
      total > 0 ? formatChartNumber(slice.value / total, 'percent', locale) : ''
    ].filter(Boolean);
    const boxWidth = Math.min(width - 8, Math.max(...lines.map(line => line.length * 6.1 + 18)));
    const boxHeight = 14 + lines.length * 14;
    return {
      x: clamp(center.x - boxWidth / 2, 4, Math.max(4, width - boxWidth - 4)),
      y: clamp(center.y - boxHeight / 2, 4, Math.max(4, height - boxHeight - 4)),
      width: boxWidth,
      height: boxHeight,
      lines
    };
  });

  onMount(() => {
    if (!container) return;
    const update = () => {
      const next = Math.round(container.clientWidth);
      if (next > 0) width = next;
    };
    update();
    if (typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(update);
    observer.observe(container);
    return () => observer.disconnect();
  });
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div
  class="chart-plot"
  bind:this={container}
  role="img"
  aria-label={ariaLabel}
  tabindex="0"
  onkeydown={handleKeydown}
  onfocus={handleFocus}
  onblur={handleBlur}
>
  {#if entries.length === 0}
    <p class="chart-empty">No data to display.</p>
  {:else if slices.length === 0}
    <p class="chart-empty">All slices are hidden. Toggle a slice in the legend.</p>
  {:else}
    <svg
      class="chart-svg"
      viewBox="0 0 {width} {height}"
      preserveAspectRatio="xMidYMid meet"
      aria-hidden="true"
      focusable="false"
    >
      <defs>
        {#each entries as entry, index (entry.label + index)}
          <pattern
            id="{uid}-hatch-{entry.colorIndex}"
            patternUnits="userSpaceOnUse"
            width="6"
            height="6"
            patternTransform="rotate({(entry.colorIndex * 21 + 30) % 180})"
          >
            <rect class="chart-pattern-bg chart-color-{entry.colorIndex + 1}" width="6" height="6"></rect>
            <line class="chart-pattern-line" x1="0" y1="0" x2="0" y2="6"></line>
          </pattern>
        {/each}
      </defs>

      {#each slices as slice, index (slice.label + index)}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <path
          class="chart-slice chart-color-{slice.colorIndex + 1}{active === index ? ' chart-slice--active' : ''}"
          d={slicePath(slice)}
          fill="url(#{uid}-hatch-{slice.colorIndex})"
          pointer-events="all"
          onpointerenter={() => { hover = index; }}
          onpointerleave={() => { hover = null; }}
        ></path>
      {/each}

      {#if tip}
        <g class="chart-tip" transform="translate({tip.x},{tip.y})" pointer-events="none">
          <rect class="chart-tooltip-bg" width={tip.width} height={tip.height} rx="6"></rect>
          <text class="chart-tooltip-text" x="8" y="17">{tip.lines[0]}</text>
          {#each tip.lines.slice(1) as line, index (index)}
            <text class="chart-tooltip-muted" x="8" y={31 + index * 14}>{line}</text>
          {/each}
        </g>
      {/if}
    </svg>
  {/if}
</div>

{#if spec.options.legend !== false && entries.length}
  <ul class="chart-legend" aria-label="Chart slices">
    {#each entries as entry, index (entry.label + index)}
      <li>
        <button
          class="chart-legend-item"
          type="button"
          aria-pressed={!hidden.has(index)}
          onclick={() => toggleSlice(index)}
        >
          <ChartSwatch index={entry.colorIndex} {uid} kind="pattern" />
          <span>{entry.label}</span>
          <span class="chart-legend-meta">
            {formatChartNumber(entry.value, series?.format ?? null, locale, spec.options.currency)}
            {#if entry.count > 1}· {entry.count} slices{/if}
          </span>
        </button>
      </li>
    {/each}
  </ul>
{/if}

<p class="chart-live" aria-live="polite">{announcement}</p>
