<script lang="ts">
  import { appLocale, parseChartSpec, type ChartAttachment } from '../../chart-spec';
  import { renderMarkdown } from '../../markdown';
  import { splitPageBodySegments } from './page-body-segments';
  import ChartSkeleton from '../chat/ChartSkeleton.svelte';
  import ChartView from '../chat/ChartView.svelte';

  let {
    body,
    pageId,
    sectionKey,
    agentWriting,
    onChatAboutPrompt,
    attachments = [],
    lineOffset = 0,
    readOnlyChecks = false
  }: {
    body: string;
    pageId: string;
    sectionKey: string;
    agentWriting: boolean;
    onChatAboutPrompt: (promptText: string) => void;
    attachments?: ChartAttachment[];
    /** Lines before this slice in the page body, so a checkbox addresses the right line. */
    lineOffset?: number;
    /** The draft differs from the saved page, so the checkboxes are read-only. */
    readOnlyChecks?: boolean;
  } = $props();

  const sections = $derived(splitPageBodySegments(body));
  const messageId = $derived('page:' + pageId + ':' + sectionKey);
  const locale = appLocale();
  const identity = null;

  function chartFence(raw: string): string {
    const marker = '\x60\x60\x60';
    return marker + 'chart\n' + raw + '\n' + marker;
  }

  function capErrorText(value: string, limit = 1024): string {
    if (typeof TextEncoder === 'undefined') return value.slice(0, limit);
    const encoder = new TextEncoder();
    if (encoder.encode(value).byteLength <= limit) return value;
    const suffix = '…';
    let output = '';
    let bytes = 0;
    const contentLimit = limit - encoder.encode(suffix).byteLength;
    for (const character of Array.from(value)) {
      const size = encoder.encode(character).byteLength;
      if (bytes + size > contentLimit) break;
      output += character;
      bytes += size;
    }
    return output + suffix;
  }
</script>

<div class="page-body-content">
  {#each sections as segment, position (position)}
    {#if segment.kind === 'text'}
      {#if segment.markdown.trim()}
        <div class="page-body-text markdown" dir="auto">{@html renderMarkdown(segment.markdown, [], { taskList: true, lineOffset: lineOffset + segment.startLine, taskListDisabled: readOnlyChecks })}</div>
      {/if}
    {:else if segment.kind === 'prompt'}
      <aside class="page-prompt-card" aria-label="Prompt card">
        <p class="page-prompt-card-label">Prompt</p>
        <div class="page-prompt-card-text markdown" dir="auto">{@html renderMarkdown(segment.text)}</div>
        <button class="btn btn--secondary btn--sm" type="button" onclick={() => onChatAboutPrompt(segment.text)}>
          Chat about this
        </button>
      </aside>
    {:else if segment.kind === 'ui'}
      <div class="code-block page-ui-block">
        <div class="code-block-head"><span class="code-language">ui</span></div>
        <pre><code>{segment.raw}</code></pre>
        <p class="page-ui-explanation">Widgets need a chat to run.</p>
      </div>
    {:else if !segment.closed}
      {#if agentWriting}
        <ChartSkeleton label="Chart is being generated" caption="Rendering chart…" />
      {:else}
        <figure class="chart-view chart-view--error" role="group" aria-label="Chart incomplete">
          <figcaption>
            <span class="chart-kicker">Chart</span>
            <p class="chart-title">Chart incomplete</p>
          </figcaption>
          <p class="chart-error-message">The page section ended before this chart finished generating.</p>
          <details class="chart-table-toggle">
            <summary>Raw chart fence</summary>
            <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
            <pre class="chart-spec-pre" tabindex="0">{chartFence(segment.raw)}</pre>
          </details>
        </figure>
      {/if}
    {:else}
      {@const parsed = parseChartSpec(segment.raw)}
      {#if !parsed.ok}
        <figure class="widget-error page-chart-error" role="group" aria-label="Chart unavailable">
          <figcaption>
            <span class="widget-kicker">Chart</span>
            <p class="widget-error-title">Chart unavailable</p>
          </figcaption>
          <p class="widget-error-message">{capErrorText(parsed.error.message)}</p>
          <details class="widget-error-details">
            <summary>Raw chart fence</summary>
            <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
            <pre class="widget-raw" tabindex="0">{chartFence(segment.raw)}</pre>
          </details>
        </figure>
      {:else}
        <div class="page-chart" data-page-chart-message-id={messageId} data-allow-snapshot="false">
          <svelte:boundary>
            <ChartView
              raw={segment.raw}
              {locale}
              {messageId}
              {attachments}
              fenceIndex={segment.index}
              {identity}
              allowSnapshot={false}
            />
            {#snippet failed(error)}
              <figure class="chart-view chart-view--error" role="group" aria-label="Chart failed to render">
                <figcaption>
                  <span class="chart-kicker">Chart</span>
                  <p class="chart-title">Chart failed to render</p>
                </figcaption>
                <p class="chart-error-message">{error instanceof Error ? error.message : 'The chart could not be drawn.'}</p>
                <details class="chart-table-toggle">
                  <summary>Raw chart fence</summary>
                  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
                  <pre class="chart-spec-pre" tabindex="0">{chartFence(segment.raw)}</pre>
                </details>
              </figure>
            {/snippet}
          </svelte:boundary>
        </div>
      {/if}
    {/if}
  {/each}
</div>

<style>
  .page-prompt-card {
    display: grid;
    gap: .6rem;
    margin: .75rem 0;
    padding: .85rem;
    border: 1px solid var(--border, rgba(127,127,127,.24));
    border-radius: .55rem;
    background: var(--surface-raised, rgba(127,127,127,.08));
  }
  .page-prompt-card-label {
    margin: 0;
    color: var(--text-muted, #888);
    font-size: .75rem;
    font-weight: 650;
    letter-spacing: .04em;
    text-transform: uppercase;
  }
  .page-prompt-card-text { min-width: 0; overflow-wrap: anywhere; }
  .page-prompt-card-text :global(p:first-child) { margin-top: 0; }
  .page-prompt-card-text :global(p:last-child) { margin-bottom: 0; }
  .page-ui-explanation { margin: .45rem 0 0; color: var(--text-muted, #888); font-size: .85rem; }
  .page-chart { min-width: 0; }
  /* The checklist box is a target, so it keeps the house sizes: the 24 px
     WCAG 2.5.8 minimum on the desktop and the 44 px phone target. */
  :global(.page-body-text input.page-task-item) {
    width: 24px;
    height: 24px;
    min-width: 24px;
    margin: 0 .35rem 0 0;
    vertical-align: middle;
  }
  @media (max-width: 639px) {
    :global(.page-body-text input.page-task-item) {
      width: 44px;
      height: 44px;
      min-width: 44px;
    }
  }
</style>
