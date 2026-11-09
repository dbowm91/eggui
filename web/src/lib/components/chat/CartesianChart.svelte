<script lang="ts">
  import { onMount } from 'svelte';
  import {
    MAX_SCATTER_POINTS,
    appLocale,
    buildChartModel,
    chartAriaLabel,
    formatChartAxisNumber,
    formatChartNumber,
    type ChartSpec
  } from '../../chart-spec';
  import {
    CHART_HEIGHT,
    areaPath,
    categoryStride,
    chartUid,
    clamp,
    linePath,
    niceDomain,
    stackSeries,
    valueToPixel,
    type NullablePoint
  } from '../../chart-geometry';
  import ChartSwatch from './ChartSwatch.svelte';

  type ChartKind = 'bar' | 'line' | 'area' | 'scatter';

  let { spec, kind, locale = appLocale() }: { spec: ChartSpec; kind: ChartKind; locale?: string } = $props();

  const uid = chartUid();
  const height = CHART_HEIGHT;
  const n = $derived(spec.rowCount);

  let container: HTMLDivElement;
  let width = $state(560);
  let hidden = $state<Set<number>>(new Set());
  let active = $state<number | null>(null);
  let hover = $state<number | null>(null);
  let focusSeries = $state(0);
  let announcement = $state('');

  const model = $derived(buildChartModel(spec, locale));
  const visible = $derived(
    model.series
      .map((series, index) => ({ ...series, index }))
      .filter(series => !hidden.has(series.index))
  );
  const ariaLabel = $derived(chartAriaLabel(spec, locale));
  const stacked = $derived(Boolean(spec.options.stacked) && (kind === 'bar' || kind === 'area'));
  const horizontal = $derived(kind === 'bar' && Boolean(spec.options.horizontal));

  const layout = $derived.by(() => {
    const longest = model.categories.reduce((max, category) => Math.max(max, category.label.length), 0);
    const left = horizontal ? clamp(longest * 6.2 + 14, 76, 146) : 60;
    const right = 14;
    const top = 12;
    const bottom = 36;
    return {
      left,
      right,
      top,
      bottom,
      plotWidth: Math.max(40, width - left - right),
      plotHeight: Math.max(40, height - top - bottom)
    };
  });

  const valueFormat = $derived(visible[0]?.format ?? spec.series[0]?.format ?? null);

  function domainFrom(values: Array<number | null>, beginAtZero: boolean) {
    let min = Number.POSITIVE_INFINITY;
    let max = Number.NEGATIVE_INFINITY;
    let found = false;
    for (const value of values) {
      if (value === null) continue;
      found = true;
      min = Math.min(min, value);
      max = Math.max(max, value);
    }
    if (!found) return niceDomain(0, 1, { count: 5 });
    return niceDomain(min, max, {
      beginAtZero,
      count: width < 420 ? 4 : 5
    });
  }

  const yDomain = $derived.by(() => {
    if (stacked) {
      const totals: number[] = [];
      for (let row = 0; row < n; row += 1) {
        let positive = 0;
        let negative = 0;
        for (const series of visible) {
          const value = series.values[row];
          if (value === null) continue;
          if (value >= 0) positive += value;
          else negative += value;
        }
        totals.push(positive, negative);
      }
      return domainFrom(totals, true);
    }
    const values: Array<number | null> = [];
    for (const series of visible) values.push(...series.values);
    const beginAtZero = spec.options.beginAtZero || kind === 'bar' || kind === 'area';
    return domainFrom(values, beginAtZero);
  });

  const stack = $derived(stackSeries(visible.map(series => series.values), stacked));

  const xCenters = $derived(
    Array.from({ length: n }, (_, index) => layout.left + (layout.plotWidth / Math.max(1, n)) * (index + 0.5))
  );

  const xNumericDomain = $derived.by(() => {
    const values = model.categories
      .map(category => category.numeric)
      .filter((value): value is number => value !== null);
    if (!values.length) return niceDomain(0, 1, { count: 4 });
    return niceDomain(Math.min(...values), Math.max(...values), {
      count: width < 420 ? 3 : 5
    });
  });

  function valueY(value: number): number {
    return valueToPixel(value, yDomain, layout.top, layout.plotHeight);
  }

  function valueX(value: number): number {
    const span = yDomain.max - yDomain.min || 1;
    return layout.left + ((value - yDomain.min) / span) * layout.plotWidth;
  }

  function numericX(value: number): number {
    const span = xNumericDomain.max - xNumericDomain.min || 1;
    return layout.left + ((value - xNumericDomain.min) / span) * layout.plotWidth;
  }

  type BarRect = {
    key: string;
    x: number;
    y: number;
    w: number;
    h: number;
    colorIndex: number;
    rowIndex: number;
  };

  const barRects = $derived.by(() => {
    if (kind !== 'bar') return [] as BarRect[];
    const band = horizontal ? layout.plotHeight / Math.max(1, n) : layout.plotWidth / Math.max(1, n);
    const group = band * 0.72;
    const count = Math.max(1, visible.length);
    const size = stacked ? group : group / count;
    const rects: BarRect[] = [];

    for (let row = 0; row < n; row += 1) {
      for (let index = 0; index < visible.length; index += 1) {
        const point = stack[index]?.[row];
        if (!point) continue;
        const series = visible[index];
        const offset = stacked ? 0 : index * size;
        if (horizontal) {
          const start = clamp(valueX(point.lower), layout.left, layout.left + layout.plotWidth);
          const end = clamp(valueX(point.upper), layout.left, layout.left + layout.plotWidth);
          rects.push({
            key: `${series.index}-${row}`,
            x: Math.min(start, end),
            y: layout.top + band * row + (band - group) / 2 + offset,
            w: Math.max(1, Math.abs(end - start)),
            h: Math.max(1, size - 2),
            colorIndex: series.index,
            rowIndex: row
          });
        } else {
          const top = clamp(valueY(point.upper), layout.top, layout.top + layout.plotHeight);
          const bottom = clamp(valueY(point.lower), layout.top, layout.top + layout.plotHeight);
          rects.push({
            key: `${series.index}-${row}`,
            x: layout.left + band * row + (band - group) / 2 + offset,
            y: Math.min(top, bottom),
            w: Math.max(1, size - 2),
            h: Math.max(1, Math.abs(bottom - top)),
            colorIndex: series.index,
            rowIndex: row
          });
        }
      }
    }
    return rects;
  });

  const points = $derived.by(() => {
    if (kind === 'bar') return [] as Array<Array<NullablePoint>>;
    return visible.map((series, index) =>
      series.values.map((value, row) => {
        if (value === null) return null;
        const point = stack[index]?.[row];
        const plotted = stacked && point ? point.upper : value;
        if (kind === 'scatter') {
          const xValue = model.categories[row]?.numeric;
          if (xValue === null || xValue === undefined) return null;
          return { x: numericX(xValue), y: valueY(value) };
        }
        return { x: xCenters[row], y: valueY(plotted) };
      })
    );
  });

  const scatterRender = $derived.by(() => {
    if (kind !== 'scatter') return { series: points, truncated: false };
    let remaining = MAX_SCATTER_POINTS;
    let truncated = false;
    const series = points.map(seriesPoints =>
      seriesPoints.map(point => {
        if (!point) return null;
        if (remaining <= 0) {
          truncated = true;
          return null;
        }
        remaining -= 1;
        return point;
      })
    );
    return { series, truncated };
  });

  const areaPaths = $derived.by(() => {
    if (kind !== 'area') return [] as string[];
    return visible.map((series, index) => {
      const upper: NullablePoint[] = series.values.map((value, row) => {
        const point = stack[index]?.[row];
        if (value === null || !point) return null;
        return { x: xCenters[row], y: clamp(valueY(point.upper), layout.top, layout.top + layout.plotHeight) };
      });
      const lower: NullablePoint[] = series.values.map((value, row) => {
        const point = stack[index]?.[row];
        if (value === null || !point) return null;
        return { x: xCenters[row], y: clamp(valueY(point.lower), layout.top, layout.top + layout.plotHeight) };
      });
      return areaPath(upper, lower);
    });
  });

  const yTicks = $derived(yDomain.ticks);
  const xLabelStride = $derived(categoryStride(n, width < 420 ? 4 : 8));
  const xTicks = $derived.by(() => {
    if (kind === 'scatter') return xNumericDomain.ticks;
    return Array.from({ length: n }, (_, index) => index).filter(index => index % xLabelStride === 0);
  });

  function shortLabel(label: string): string {
    return label.length > 18 ? `${label.slice(0, 17)}…` : label;
  }

  function describePoint(row: number, seriesIndex: number): string {
    const category = model.categories[row];
    if (!category) return '';
    const series = visible[Math.min(seriesIndex, Math.max(0, visible.length - 1))];
    if (!series) return `${category.label}. All series are hidden.`;
    const value = series.values[row];
    if (value === null || value === undefined) return `${category.label}. ${series.name}: no value.`;
    return `${category.label}. ${series.name}: ${formatChartNumber(value, series.format, locale, spec.options.currency)}.`;
  }

  function handleFocus() {
    if (active === null && n > 0) {
      active = 0;
      announcement = describePoint(0, focusSeries);
    }
  }

  function handleBlur() {
    active = null;
    announcement = '';
  }

  function handleKeydown(event: KeyboardEvent) {
    if (n === 0) return;
    if (event.key === 'ArrowRight') {
      event.preventDefault();
      active = clamp((active ?? -1) + 1, 0, n - 1);
    } else if (event.key === 'ArrowLeft') {
      event.preventDefault();
      active = clamp((active ?? n) - 1, 0, n - 1);
    } else if (event.key === 'Home') {
      event.preventDefault();
      active = 0;
    } else if (event.key === 'End') {
      event.preventDefault();
      active = n - 1;
    } else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      if (visible.length < 2) return;
      const delta = event.key === 'ArrowDown' ? 1 : -1;
      focusSeries = (focusSeries + delta + visible.length) % visible.length;
    } else if (event.key === 'Escape') {
      active = null;
      announcement = '';
      return;
    } else {
      return;
    }
    if (active !== null) announcement = describePoint(active, focusSeries);
  }

  function toggleSeries(index: number) {
    const next = new Set(hidden);
    if (next.has(index)) next.delete(index);
    else next.add(index);
    hidden = next;
    if (focusSeries >= visible.length) focusSeries = Math.max(0, visible.length - 1);
    if (active !== null) announcement = describePoint(active, focusSeries);
  }

  const tipIndex = $derived(active ?? hover);
  const tip = $derived.by(() => {
    const row = tipIndex;
    if (row === null || !model.categories[row] || visible.length === 0) return null;
    const lines = [model.categories[row].label];
    for (const series of visible) {
      const value = series.values[row];
      if (value === null || value === undefined) continue;
      lines.push(`${series.name}: ${formatChartNumber(value, series.format, locale, spec.options.currency)}`);
      if (lines.length >= 9) break;
    }
    if (lines.length === 1) return null;

    let anchorX = xCenters[row] ?? layout.left;
    let anchorY = layout.top;
    if (kind === 'scatter') {
      const xValue = model.categories[row].numeric;
      if (xValue !== null) anchorX = numericX(xValue);
      const values = visible.map(series => series.values[row]).filter((value): value is number => value !== null);
      if (values.length) anchorY = Math.min(...values.map(valueY));
    } else if (horizontal) {
      anchorX = valueX(0);
      anchorY = layout.top + (layout.plotHeight / Math.max(1, n)) * (row + 0.5);
    } else {
      const values = visible.map(series => series.values[row]).filter((value): value is number => value !== null);
      if (values.length) anchorY = Math.min(...values.map(valueY));
    }

    const boxWidth = Math.min(
      layout.plotWidth,
      Math.max(...lines.map(line => line.length * 6.1 + 18))
    );
    const boxHeight = 14 + lines.length * 14;
    const x = clamp(anchorX - boxWidth / 2, layout.left, layout.left + layout.plotWidth - boxWidth);
    const y = clamp(anchorY - boxHeight - 8, layout.top, layout.top + layout.plotHeight - boxHeight);
    return { x, y, width: boxWidth, height: boxHeight, lines };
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
  {#if visible.length === 0}
    <p class="chart-empty">All series are hidden. Toggle a series in the legend.</p>
  {:else if !model.hasValues}
    <p class="chart-empty">No data to display.</p>
  {:else}
    <svg
      class="chart-svg"
      viewBox="0 0 {width} {height}"
      preserveAspectRatio="xMidYMid meet"
      aria-hidden="true"
      focusable="false"
    >
      <defs>
        {#each visible as series (series.key)}
          <pattern
            id="{uid}-hatch-{series.index}"
            patternUnits="userSpaceOnUse"
            width="6"
            height="6"
            patternTransform="rotate({(series.index * 21 + 30) % 180})"
          >
            <rect class="chart-pattern-bg chart-color-{series.index + 1}" width="6" height="6"></rect>
            <line class="chart-pattern-line" x1="0" y1="0" x2="0" y2="6"></line>
          </pattern>
        {/each}
      </defs>

      {#if horizontal}
        {#each yDomain.ticks as tick (tick)}
          <line
            class="chart-grid-line"
            x1={valueX(tick)}
            y1={layout.top}
            x2={valueX(tick)}
            y2={layout.top + layout.plotHeight}
          ></line>
          <text class="chart-tick" x={valueX(tick)} y={height - 18} text-anchor="middle">
            {formatChartAxisNumber(tick, valueFormat, locale, spec.options.currency)}
          </text>
        {/each}
        {#each model.categories as category, row (row)}
          <text
            class="chart-tick"
            x={layout.left - 8}
            y={layout.top + (layout.plotHeight / Math.max(1, n)) * (row + 0.5) + 4}
            text-anchor="end"
          >{shortLabel(category.label)}</text>
        {/each}
      {:else}
        {#each yTicks as tick (tick)}
          <line
            class="chart-grid-line"
            x1={layout.left}
            y1={valueY(tick)}
            x2={layout.left + layout.plotWidth}
            y2={valueY(tick)}
          ></line>
          <text class="chart-tick" x={layout.left - 8} y={valueY(tick) + 4} text-anchor="end">
            {formatChartAxisNumber(tick, valueFormat, locale, spec.options.currency)}
          </text>
        {/each}
        {#each xTicks as row (row)}
          <text
            class="chart-tick"
            x={kind === 'scatter' ? numericX(row) : xCenters[row]}
            y={layout.top + layout.plotHeight + 18}
            text-anchor="middle"
          >
            {kind === 'scatter'
              ? formatChartAxisNumber(row, spec.x.format, locale, spec.options.currency)
              : shortLabel(model.categories[row].label)}
          </text>
        {/each}
      {/if}

      <line
        class="chart-axis-line"
        x1={layout.left}
        y1={layout.top}
        x2={layout.left}
        y2={layout.top + layout.plotHeight}
      ></line>
      <line
        class="chart-axis-line"
        x1={layout.left}
        y1={layout.top + layout.plotHeight}
        x2={layout.left + layout.plotWidth}
        y2={layout.top + layout.plotHeight}
      ></line>

      {#if horizontal}
        <text
          class="chart-axis-label"
          x={12}
          y={layout.top + layout.plotHeight / 2}
          text-anchor="middle"
          transform="rotate(-90 12 {layout.top + layout.plotHeight / 2})"
        >{spec.x.label}</text>
        <text
          class="chart-axis-label"
          x={layout.left}
          y={height - 2}
          text-anchor="start"
        >{spec.yLabel}</text>
      {:else}
        <text
          class="chart-axis-label"
          x={12}
          y={layout.top + layout.plotHeight / 2}
          text-anchor="middle"
          transform="rotate(-90 12 {layout.top + layout.plotHeight / 2})"
        >{spec.yLabel}</text>
        <text
          class="chart-axis-label"
          x={layout.left + layout.plotWidth / 2}
          y={height - 2}
          text-anchor="middle"
        >{spec.x.label}</text>
      {/if}

      {#if kind === 'bar'}
        {#each barRects as rect (rect.key)}
          <rect
            class="chart-bar{active === rect.rowIndex ? ' chart-bar--active' : ''} chart-color-{rect.colorIndex + 1}"
            x={rect.x}
            y={rect.y}
            width={rect.w}
            height={rect.h}
            rx="2"
            fill="url(#{uid}-hatch-{rect.colorIndex})"
          ></rect>
        {/each}
      {:else if kind === 'area'}
        {#each areaPaths as path, index (visible[index].key)}
          <path
            class="chart-area chart-color-{visible[index].index + 1} chart-dash-{visible[index].index % 8}"
            d={path}
            fill="url(#{uid}-hatch-{visible[index].index})"
          ></path>
        {/each}
        {#each points as seriesPoints, index (visible[index].key)}
          <path
            class="chart-line chart-color-{visible[index].index + 1} chart-dash-{visible[index].index % 8}"
            d={linePath(seriesPoints)}
          ></path>
        {/each}
      {:else if kind === 'line'}
        {#each points as seriesPoints, index (visible[index].key)}
          <path
            class="chart-line chart-color-{visible[index].index + 1} chart-dash-{visible[index].index % 8}"
            d={linePath(seriesPoints)}
          ></path>
        {/each}
      {:else}
        {#each scatterRender.series as seriesPoints, index (visible[index].key)}
          {#each seriesPoints as point, row (row)}
            {#if point}
              <circle
                class="chart-dot chart-color-{visible[index].index + 1}"
                cx={point.x}
                cy={point.y}
                r="3.5"
                fill="currentColor"
              ></circle>
            {/if}
          {/each}
        {/each}
      {/if}

      {#if kind !== 'bar' && kind !== 'scatter' && spec.rowCount <= 80}
        {#each points as seriesPoints, index (visible[index].key)}
          {#each seriesPoints as point, row (row)}
            {#if point}
              <circle
                class="chart-dot chart-color-{visible[index].index + 1}"
                cx={point.x}
                cy={point.y}
                r="2.6"
                fill="currentColor"
              ></circle>
            {/if}
          {/each}
        {/each}
      {/if}

      {#if active !== null && kind !== 'bar'}
        {#if kind === 'scatter'}
          {#each scatterRender.series as seriesPoints, index (visible[index].key)}
            {@const point = seriesPoints[active]}
            {#if point}
              <circle
                class="chart-dot chart-color-{visible[index].index + 1}"
                cx={point.x}
                cy={point.y}
                r="5.5"
                fill="currentColor"
              ></circle>
            {/if}
          {/each}
        {:else}
          <line
            class="chart-guide"
            x1={xCenters[active]}
            y1={layout.top}
            x2={xCenters[active]}
            y2={layout.top + layout.plotHeight}
          ></line>
          {#each points as seriesPoints, index (visible[index].key)}
            {@const point = seriesPoints[active]}
            {#if point}
              <circle
                class="chart-dot chart-color-{visible[index].index + 1}"
                cx={point.x}
                cy={point.y}
                r="5"
                fill="currentColor"
              ></circle>
            {/if}
          {/each}
        {/if}
      {/if}

      {#if tip}
        <g class="chart-tip" transform="translate({tip.x},{tip.y})" pointer-events="none">
          <rect class="chart-tooltip-bg" width={tip.width} height={tip.height} rx="6"></rect>
          <text class="chart-tooltip-text" x="8" y="17">{tip.lines[0]}</text>
          {#each tip.lines.slice(1) as line, index (index)}
            <text class="chart-tooltip-muted" x="8" y={31 + index * 14}>{line}</text>
          {/each}
        </g>
      {/if}

      {#each Array.from({ length: n }, (_, index) => index) as row (row)}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <rect
          class="chart-band"
          x={horizontal ? layout.left : layout.left + (layout.plotWidth / Math.max(1, n)) * row}
          y={horizontal ? layout.top + (layout.plotHeight / Math.max(1, n)) * row : layout.top}
          width={horizontal ? layout.plotWidth : layout.plotWidth / Math.max(1, n)}
          height={horizontal ? layout.plotHeight / Math.max(1, n) : layout.plotHeight}
          fill="transparent"
          pointer-events="all"
          onpointerenter={() => { hover = row; }}
          onpointerleave={() => { hover = null; }}
        ></rect>
      {/each}
    </svg>
  {/if}
</div>

{#if spec.options.legend !== false}
  <ul class="chart-legend" aria-label="Chart series">
    {#each model.series as series, index (series.key)}
      <li>
        <button
          class="chart-legend-item"
          type="button"
          aria-pressed={!hidden.has(index)}
          onclick={() => toggleSeries(index)}
        >
          <ChartSwatch
            index={index}
            {uid}
            kind={kind === 'bar'
              ? 'pattern'
              : kind === 'area'
                ? 'area'
                : kind === 'scatter'
                  ? 'dot'
                  : 'line'}
          />
          {series.name}
        </button>
      </li>
    {/each}
  </ul>
{/if}

{#if kind === 'scatter' && scatterRender.truncated}
  <p class="chart-note">Showing the first {MAX_SCATTER_POINTS.toLocaleString(locale)} points.</p>
{/if}

<p class="chart-live" aria-live="polite">{announcement}</p>
