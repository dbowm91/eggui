<script lang="ts">
  import { app } from '../../app-state.svelte';
  import { parseAttachmentHref } from '../../document-viewer';
  import { MAX_CHART_SEGMENTS, chartSpecHasQuery, type ChartAttachment } from '../../chart-spec';
  import { CHART_PLACEHOLDER_HEIGHT } from '../../chart-geometry';
  import { splitMessageSegments } from '../../markdown-segments';
  import { sha256Hex } from '../../sha256';
  import WidgetSurface from '../widgets/WidgetSurface.svelte';
  import WidgetErrorCard from '../widgets/WidgetErrorCard.svelte';
  import ChartSkeleton from './ChartSkeleton.svelte';
  import ChartView from './ChartView.svelte';
  import LazyMount from './LazyMount.svelte';

  let {
    source,
    messageId = '',
    renderText,
    streaming = false,
    attachments = [],
    allowSnapshot = false
  }: {
    source: string;
    messageId?: string;
    renderText?: (markdown: string) => string;
    streaming?: boolean;
    attachments?: ChartAttachment[];
    allowSnapshot?: boolean;
  } = $props();

  function handleCitationClick(event: MouseEvent) {
    if (event.button !== 0 || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    const anchor = event.target instanceof Element ? event.target.closest<HTMLAnchorElement>('a[href]') : null;
    if (!anchor) return;
    const parsed = parseAttachmentHref(anchor.getAttribute('href') ?? '');
    if (!parsed || parsed.page === null) return;

    event.preventDefault();
    const attachment = attachments.find(item => item.attachment_id === parsed.id);
    app.openDocumentViewer({ attachmentId: parsed.id, name: attachment?.name ?? parsed.id, page: parsed.page });
  }

  function attachmentCitationAction(node: HTMLElement) {
    node.addEventListener('click', handleCitationClick);
    return {
      destroy() {
        node.removeEventListener('click', handleCitationClick);
      }
    };
  }

  type Prepared =
    | { kind: 'text'; markdown: string }
    | {
        kind: 'chart' | 'ui';
        raw: string;
        index: number;
        closed: boolean;
        ordinal: number;
        memoKey: string;
        /** Query-backed charts mount lazily; inline-value charts render now. */
        lazy: boolean;
      };

  const hashCache = new Map<string, string>();
  const queryCache = new Map<string, boolean>();

  function cachedHash(raw: string): string {
    const known = hashCache.get(raw);
    if (known) return known;
    const hash = sha256Hex(raw);
    if (hashCache.size > 32) hashCache.clear();
    hashCache.set(raw, hash);
    return hash;
  }

  /** Parsing the spec twice per streaming token would defeat the lazy mount. */
  function cachedChartHasQuery(raw: string): boolean {
    const known = queryCache.get(raw);
    if (known !== undefined) return known;
    const hasQuery = chartSpecHasQuery(raw);
    if (queryCache.size > 32) queryCache.clear();
    queryCache.set(raw, hasQuery);
    return hasQuery;
  }

  const prepared = $derived.by<Prepared[]>(() => {
    let ordinal = 0;
    return splitMessageSegments(source).map(segment => {
      if (segment.kind === 'text') return { kind: 'text', markdown: segment.markdown };
      const current = ordinal;
      ordinal += 1;
      return {
        kind: segment.kind,
        raw: segment.raw,
        index: segment.index,
        closed: segment.closed,
        ordinal: current,
        memoKey: `${messageId}:${segment.kind}:${segment.index}:${cachedHash(segment.raw)}`,
        lazy: segment.closed && segment.kind === 'chart' && cachedChartHasQuery(segment.raw)
      };
    });
  });
</script>

{#each prepared as segment, index (index)}
  {#if segment.kind === 'text'}
    {#if segment.markdown.trim()}
      <div class="markdown" dir="auto" use:attachmentCitationAction>{@html renderText ? renderText(segment.markdown) : app.renderMessage(segment.markdown, attachments)}</div>
    {/if}
  {:else if segment.ordinal < MAX_CHART_SEGMENTS}
    {#if !segment.closed}
      {#if streaming}
        <ChartSkeleton
          label={segment.kind === 'chart' ? 'Chart is being generated' : 'Widget is being generated'}
          caption={segment.kind === 'chart' ? 'Rendering chart…' : 'Rendering widget…'}
        />
      {:else if segment.kind === 'chart'}
        <figure class="chart-view chart-view--error">
          <figcaption>
            <span class="chart-kicker">Chart</span>
            <p class="chart-title">Chart incomplete</p>
          </figcaption>
          <p class="chart-error-message">
            The response ended before this chart finished generating.
          </p>
          <details class="chart-table-toggle">
            <summary>Raw chart spec</summary>
            <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
            <pre class="chart-spec-pre" tabindex="0">{segment.raw.slice(0, 8_000)}</pre>
          </details>
          {#if segment.raw.length > 8_000}
            <p class="chart-note">The raw spec is truncated for display.</p>
          {/if}
        </figure>
      {:else}
        <WidgetErrorCard
          title="Widget incomplete"
          message="The response ended before this widget finished generating."
          raw={segment.raw}
        />
      {/if}
    {:else}
      {#key segment.memoKey}
        {#if segment.kind === 'chart'}
          <LazyMount height={CHART_PLACEHOLDER_HEIGHT} label="Loading chart" eager={!segment.lazy}>
            <svelte:boundary>
              <ChartView raw={segment.raw} {messageId} {attachments} fenceIndex={segment.index} {allowSnapshot} />
              {#snippet failed(error)}
                <figure class="chart-view chart-view--error">
                  <figcaption>
                    <span class="chart-kicker">Chart</span>
                    <p class="chart-title">Chart failed to render</p>
                  </figcaption>
                  <p class="chart-error-message">
                    {error instanceof Error ? error.message : 'The chart could not be drawn.'}
                  </p>
                  <details class="chart-table-toggle">
                    <summary>Raw chart spec</summary>
                    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
                    <pre class="chart-spec-pre" tabindex="0">{segment.raw.slice(0, 8_000)}</pre>
                  </details>
                </figure>
              {/snippet}
            </svelte:boundary>
          </LazyMount>
        {:else}
          <WidgetSurface raw={segment.raw} {messageId} fenceIndex={segment.index} {attachments} {allowSnapshot} />
        {/if}
      {/key}
    {/if}
  {:else}
    <div class="code-block chart-overflow">
      <div class="code-block-head"><span class="code-language">{segment.kind}</span></div>
      <pre><code>{segment.raw}</code></pre>
    </div>
    {#if segment.ordinal === MAX_CHART_SEGMENTS}
      <p class="chart-note">Only the first {MAX_CHART_SEGMENTS} interactive widgets in a message are rendered.</p>
    {/if}
  {/if}
{/each}
