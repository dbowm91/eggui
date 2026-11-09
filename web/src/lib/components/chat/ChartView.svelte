<script lang="ts">
  import { app } from '../../app-state.svelte';
  import {
    CHART_TYPE_LABELS,
    MAX_CHART_DISPLAY_ROWS,
    appLocale,
    buildChartModel,
    chartRequiredColumns,
    chartTable,
    chartTsv,
    chartWithRows,
    parseChartSpec,
    type ChartAttachment,
    type ChartRow,
    type ChartSpec
  } from '../../chart-spec';
  import { AttachmentLoadError, loadAttachmentBytes } from '../../data/attachment-cache';
  import { chartWidgetIdentity, type ChartWidgetIdentity } from '../../data/snapshot';
  import { MAX_INPUT_BYTES, dataFormatForAttachment, type DataQuery } from '../../data/transform';
  import { computeData } from '../../data/worker-client';
  import { Copy, FileJson, MessageSquare, X } from '@lucide/svelte';
  import AreaChart from './AreaChart.svelte';
  import BarChart from './BarChart.svelte';
  import ChartSkeleton from './ChartSkeleton.svelte';
  import LineChart from './LineChart.svelte';
  import PieChart from './PieChart.svelte';
  import ScatterChart from './ScatterChart.svelte';

  let {
    raw,
    locale = appLocale(),
    messageId = '',
    attachments = [],
    fenceIndex,
    identity: providedIdentity = null,
    allowSnapshot = false
  }: {
    raw: string;
    locale?: string;
    messageId?: string;
    attachments?: ChartAttachment[];
    fenceIndex?: number;
    /** Pre-computed identity for a chart inside a `ui` fence. */
    identity?: ChartWidgetIdentity | null;
    allowSnapshot?: boolean;
  } = $props();

  type QueryState = {
    status: 'idle' | 'loading' | 'ready' | 'error';
    columns: string[];
    rows: ChartRow[];
    warnings: string[];
    error: string;
    snapshot: boolean;
  };

  let dismissed = $state(false);
  let queryState = $state<QueryState>({
    status: 'idle',
    columns: [],
    rows: [],
    warnings: [],
    error: '',
    snapshot: false
  });
  let queryGeneration = 0;

  const parsed = $derived(parseChartSpec(raw));
  const query = $derived(parsed.ok ? parsed.spec.query : null);
  const identity = $derived(
    parsed.ok && parsed.spec.query && messageId
      ? providedIdentity
        ?? (typeof fenceIndex === 'number' && fenceIndex >= 0 ? chartWidgetIdentity(fenceIndex, raw) : null)
      : null
  );
  const attachmentId = $derived(query?.source.attachment_id ?? '');
  const sourceAttachment = $derived(
    query
      ? attachments.find(attachment => (attachment.attachment_id ?? attachment.id) === attachmentId) ?? null
      : null
  );
  const sourceName = $derived(sourceAttachment?.name ?? attachmentId);
  const effectiveSpec = $derived(
    !parsed.ok
      ? null
      : parsed.spec.query
        ? queryState.status === 'ready'
          ? chartWithRows(parsed.spec, queryState.rows)
          : null
        : parsed.spec
  );
  const model = $derived(effectiveSpec ? buildChartModel(effectiveSpec, locale) : null);
  const table = $derived(effectiveSpec ? chartTable(effectiveSpec, MAX_CHART_DISPLAY_ROWS, locale) : null);
  const warnings = $derived([
    ...parsed.warnings,
    ...queryState.warnings,
    ...(model?.warnings ?? [])
  ]);
  const computing = $derived(Boolean(query) && (queryState.status === 'idle' || queryState.status === 'loading'));
  const queryError = $derived(Boolean(query) && queryState.status === 'error');

  function failQuery(message: string): void {
    queryState = {
      status: 'error',
      columns: [],
      rows: [],
      warnings: [],
      error: message.slice(0, 300),
      snapshot: false
    };
  }

  function readyQuery(columns: string[], rows: ChartRow[], warnings: string[], snapshot: boolean): void {
    if (!parsed.ok) return;
    const missing = chartRequiredColumns(parsed.spec).filter(column => !columns.includes(column));
    if (missing.length) {
      failQuery(`The computed data is missing the "${missing[0]}" column.`);
      return;
    }
    for (const row of rows) {
      const xValue = row[parsed.spec.x.key];
      if (parsed.spec.x.type === 'number' || parsed.spec.type === 'scatter') {
        if (xValue !== null && (typeof xValue !== 'number' || !Number.isFinite(xValue))) {
          failQuery(`The computed x column "${parsed.spec.x.key}" is not numeric.`);
          return;
        }
      } else if (parsed.spec.x.type === 'time'
        && xValue !== null && typeof xValue !== 'string' && typeof xValue !== 'number') {
        failQuery(`The computed x column "${parsed.spec.x.key}" is not a date.`);
        return;
      }
      for (const series of parsed.spec.series) {
        const value = row[series.key];
        if (value === null || value === undefined) continue;
        if (typeof value !== 'number' || !Number.isFinite(value)) {
          failQuery(`The computed series "${series.name}" is not numeric.`);
          return;
        }
        if ((parsed.spec.type === 'pie' || parsed.spec.type === 'donut') && value < 0) {
          failQuery('Pie charts require non-negative computed values.');
          return;
        }
      }
    }
    queryState = { status: 'ready', columns, rows, warnings, error: '', snapshot };
  }

  async function loadQuery(
    spec: ChartSpec,
    dataQuery: DataQuery,
    generation: number,
    signal: AbortSignal
  ): Promise<void> {
    const snapshot = identity && messageId
      ? app.widgetSnapshot(messageId, identity.widget_id, identity.spec_sha256)
      : null;
    if (snapshot) {
      readyQuery(
        snapshot.columns,
        snapshot.rows as ChartRow[],
        snapshot.truncated ? ['The saved result is truncated.'] : [],
        true
      );
      return;
    }

    if (!sourceAttachment) {
      failQuery('Data source unavailable.');
      return;
    }
    if (sourceAttachment.bytes && sourceAttachment.bytes > MAX_INPUT_BYTES) {
      failQuery('The attachment is too large for local analysis.');
      return;
    }

    let bytes: ArrayBuffer;
    try {
      bytes = await loadAttachmentBytes(attachmentId);
    } catch (error) {
      if (signal.aborted || generation !== queryGeneration) return;
      failQuery(error instanceof AttachmentLoadError ? error.message : 'The attachment could not be read.');
      return;
    }
    if (bytes.byteLength > MAX_INPUT_BYTES) {
      if (generation === queryGeneration) failQuery('The attachment is too large for local analysis.');
      return;
    }

    try {
      const computed = await computeData(
        bytes,
        dataQuery,
        dataFormatForAttachment(sourceAttachment.name, sourceAttachment.media_type)
      );
      if (signal.aborted || generation !== queryGeneration) return;
      readyQuery(computed.columns, computed.rows as ChartRow[], computed.warnings, false);
      if (allowSnapshot && identity && messageId) {
        void app.writeWidgetSnapshot(messageId, {
          widget_id: identity.widget_id,
          spec_sha256: identity.spec_sha256,
          columns: computed.columns,
          rows: computed.rows,
          row_count: computed.row_count,
          truncated: computed.truncated
        });
      }
    } catch (error) {
      if (signal.aborted || generation !== queryGeneration) return;
      failQuery(error instanceof Error ? error.message : 'The local data computation failed.');
    }
  }

  $effect(() => {
    const spec = parsed.ok ? parsed.spec : null;
    const activeQuery = spec?.query ?? null;
    const generation = ++queryGeneration;
    if (!activeQuery || !spec) {
      queryState = { status: 'idle', columns: [], rows: [], warnings: [], error: '', snapshot: false };
      return;
    }
    queryState = { status: 'loading', columns: [], rows: [], warnings: [], error: '', snapshot: false };
    const controller = new AbortController();
    void loadQuery(spec, activeQuery, generation, controller.signal);
    return () => controller.abort();
  });

  function copyData() {
    if (effectiveSpec) void app.copyMessage(chartTsv(effectiveSpec));
  }

  function copySpec() {
    void app.copyMessage(raw.trim());
  }

  const MAX_FEEDBACK_BYTES = 4 * 1024;
  const MAX_FEEDBACK_SPEC_BYTES = 2 * 1024;

  /** UTF-8 byte cap that never splits a code point. */
  function truncateFeedback(value: string, limit: number): string {
    if (typeof TextEncoder === 'undefined') return value.slice(0, limit);
    const encoder = new TextEncoder();
    if (encoder.encode(value).byteLength <= limit) return value;
    let result = '';
    let bytes = 0;
    for (const character of Array.from(value)) {
      const size = encoder.encode(character).byteLength;
      if (bytes + size > limit) break;
      result += character;
      bytes += size;
    }
    return result;
  }

  function insertFeedback(text: string): void {
    app.insertWidgetText(truncateFeedback(text, MAX_FEEDBACK_BYTES), { append: true });
  }

  function boundedError(value: string): string {
    return truncateFeedback(value.replace(/\s+/g, ' ').trim().replace(/\.$/, ''), 300)
      || 'an unknown error';
  }

  function askAboutParseError(): void {
    if (parsed.ok) return;
    const spec = truncateFeedback(raw, MAX_FEEDBACK_SPEC_BYTES);
    insertFeedback(
      `The chart failed with: ${boundedError(parsed.error.message)}.\n\nChart spec:\n\`\`\`chart\n${spec}\n\`\`\`\n\nPlease correct the chart.`
    );
  }

  function askAboutQuery(): void {
    if (!parsed.ok || !parsed.spec.query) return;
    const failed = queryState.status === 'error';
    const heading = failed
      ? `The chart query failed with: ${boundedError(queryState.error)}.`
      : 'The chart query returned no rows.';
    const query = truncateFeedback(JSON.stringify(parsed.spec.query), MAX_FEEDBACK_SPEC_BYTES);
    insertFeedback(
      `${heading}\n\nSource: ${sourceName}\n\nQuery:\n\`\`\`json\n${query}\n\`\`\`\n\nPlease correct the query.`
    );
  }
</script>

{#if !parsed.ok}
  {#if dismissed}
    <p class="chart-note chart-error-dismissed">
      Chart omitted.
      <button class="chart-link" type="button" onclick={() => { dismissed = false; }}>Show details</button>
    </p>
  {:else}
    <figure class="chart-view chart-view--error">
      <figcaption>
        <div class="chart-caption-text">
          <span class="chart-kicker">Chart</span>
          <p class="chart-title">Chart unavailable</p>
        </div>
        <div class="chart-actions chart-actions--always">
          <button
            class="btn btn--ghost btn--icon btn--sm"
            type="button"
            aria-label="Ask about this"
            title="Ask about this"
            onclick={askAboutParseError}
          >
            <MessageSquare class="icon-sm" aria-hidden="true" />
          </button>
          <button
            class="btn btn--ghost btn--icon btn--sm"
            type="button"
            aria-label="Copy chart spec"
            title="Copy spec"
            onclick={copySpec}
          >
            <FileJson class="icon-sm" aria-hidden="true" />
          </button>
          <button
            class="btn btn--ghost btn--icon btn--sm"
            type="button"
            aria-label="Dismiss"
            title="Dismiss"
            onclick={() => { dismissed = true; }}
          >
            <X class="icon-sm" aria-hidden="true" />
          </button>
        </div>
      </figcaption>
      <p class="chart-error-message">{parsed.error.message}</p>
      {#if raw.length <= 8_000}
        <details class="chart-table-toggle">
          <summary>Raw chart spec</summary>
          <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
          <pre class="chart-spec-pre" tabindex="0">{raw}</pre>
        </details>
      {:else}
        <p class="chart-note">The raw spec is too large to display.</p>
      {/if}
    </figure>
  {/if}
{:else}
  <figure class="chart-view">
    <figcaption>
      <div class="chart-caption-text">
        <span class="chart-kicker">{CHART_TYPE_LABELS[parsed.spec.type]} chart</span>
        <p class="chart-title">{parsed.spec.title}</p>
        {#if parsed.spec.subtitle}
          <p class="chart-subtitle">{parsed.spec.subtitle}</p>
        {/if}
      </div>
      <div class="chart-actions">
        <button
          class="btn btn--ghost btn--icon btn--sm"
          type="button"
          aria-label="Copy data"
          title="Copy data"
          onclick={copyData}
          disabled={!effectiveSpec}
        >
          <Copy class="icon-sm" aria-hidden="true" />
        </button>
        <button
          class="btn btn--ghost btn--icon btn--sm"
          type="button"
          aria-label="Copy chart spec"
          title="Copy spec"
          onclick={copySpec}
        >
          <FileJson class="icon-sm" aria-hidden="true" />
        </button>
      </div>
    </figcaption>

    {#if parsed.spec.query}
      <p class="chart-source">Source: {sourceName} · computed locally</p>
      {#if queryState.snapshot}<p class="chart-note">Showing a saved local result.</p>{/if}
    {/if}

    {#if computing}
      <ChartSkeleton label="Chart data is being computed" caption="Computing chart data locally…" />
    {:else if queryError}
      <div class="chart-data-error" role="alert">{queryState.error}</div>
    {:else if effectiveSpec}
      {#if effectiveSpec.type === 'bar'}
        <BarChart spec={effectiveSpec} {locale} />
      {:else if effectiveSpec.type === 'line'}
        <LineChart spec={effectiveSpec} {locale} />
      {:else if effectiveSpec.type === 'area'}
        <AreaChart spec={effectiveSpec} {locale} />
      {:else if effectiveSpec.type === 'scatter'}
        <ScatterChart spec={effectiveSpec} {locale} />
      {:else}
        <PieChart spec={effectiveSpec} {locale} />
      {/if}
    {/if}

    {#if parsed.spec.query && (queryError || (queryState.status === 'ready' && queryState.rows.length === 0))}
      {#if !queryError}
        <p class="chart-note">The query returned no rows.</p>
      {/if}
      <div class="chart-feedback-row">
        <button class="btn btn--ghost btn--sm" type="button" onclick={askAboutQuery}>
          <MessageSquare class="icon-sm" aria-hidden="true" />
          Ask about this
        </button>
      </div>
    {/if}

    {#if warnings.length}
      <p class="chart-note">
        {warnings.slice(0, 3).join(' ')}
        {#if warnings.length > 3}+{warnings.length - 3} more warning{warnings.length - 3 === 1 ? '' : 's'}.{/if}
      </p>
    {/if}

    {#if table}
      <details class="chart-table-toggle">
        <summary>Data table</summary>
        <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
        <div class="chart-table-wrap" role="region" aria-label="Chart data table" tabindex="0">
          <table class="chart-table">
            <caption>{table.caption}</caption>
            <thead>
              <tr>
                {#each table.headers as header, index (index)}
                  <th scope="col">{header}</th>
                {/each}
              </tr>
            </thead>
            <tbody>
              {#each table.rows as row, index (index)}
                <tr>
                  {#each row as cell, column (column)}
                    <td>{cell}</td>
                  {/each}
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
        {#if table.truncated}
          <p class="chart-note">
            The table shows the first {table.rows.length.toLocaleString(locale)} rows; copy gets all {table.total.toLocaleString(locale)}.
          </p>
        {/if}
      </details>
    {/if}

    {#if parsed.spec.query}
      <details class="chart-query-toggle">
        <summary>View query</summary>
        <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
        <pre class="chart-spec-pre" tabindex="0">{JSON.stringify(parsed.spec.query, null, 2)}</pre>
      </details>
    {/if}
  </figure>
{/if}
