<script lang="ts">
  import { AlertTriangle, RotateCcw } from '@lucide/svelte';
  import { fallbackTable } from '../../plugins';
  import type { WidgetLogEntry } from '../../widget-log';
  import Button from '../ui/Button.svelte';
  import WidgetLogDetails from './WidgetLogDetails.svelte';

  let {
    pluginName,
    title = 'Widget unavailable',
    message,
    contentText = '',
    structuredContent = null,
    logEntries = [],
    onretry
  }: {
    pluginName: string;
    title?: string;
    message: string;
    contentText?: string;
    structuredContent?: unknown;
    logEntries?: WidgetLogEntry[];
    onretry?: () => void;
  } = $props();

  const table = $derived(fallbackTable(structuredContent));
</script>

<figure class="plugin-widget-fallback" aria-label="Plugin widget unavailable">
  <figcaption class="plugin-widget-fallback-head">
    <span class="plugin-widget-kicker">Plugin</span>
    <span class="plugin-widget-fallback-title">{title}</span>
  </figcaption>
  <p class="plugin-widget-fallback-note">
    <AlertTriangle class="icon-sm" aria-hidden="true" />
    <span>{message}</span>
  </p>
  {#if contentText}
    <p class="plugin-widget-fallback-text" dir="auto">{contentText}</p>
  {/if}
  {#if table}
    <div class="plugin-widget-fallback-table">
      <table>
        <thead>
          <tr>
            {#each table.columns as column (column)}
              <th scope="col">{column}</th>
            {/each}
          </tr>
        </thead>
        <tbody>
          {#each table.rows as row, index (index)}
            <tr>
              {#each row as cell, cellIndex (cellIndex)}
                <td>{cell}</td>
              {/each}
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
  <WidgetLogDetails entries={logEntries} />
  <div class="plugin-widget-fallback-actions">
    <span class="hint">Widget by {pluginName}. The answer above stays readable.</span>
    {#if onretry}
      <Button variant="ghost" size="sm" onclick={onretry}>
        <RotateCcw class="icon-sm" aria-hidden="true" /> Retry widget
      </Button>
    {/if}
  </div>
</figure>
