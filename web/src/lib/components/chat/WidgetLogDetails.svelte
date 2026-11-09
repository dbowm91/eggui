<script lang="ts">
  import { recentWidgetLogEntries, type WidgetLogEntry } from '../../widget-log';

  let { entries = [] }: { entries?: WidgetLogEntry[] } = $props();

  // Only the newest three lines, never the whole ring.
  const recent = $derived(recentWidgetLogEntries(entries));
</script>

{#if recent.length}
  <details class="plugin-widget-log">
    <summary>Widget log</summary>
    <ul class="plugin-widget-log-list">
      {#each recent as entry, index (index)}
        <li class="plugin-widget-log-entry">
          <span class="plugin-widget-log-level">{entry.level}</span>
          <span class="plugin-widget-log-message" dir="auto">{entry.message}</span>
        </li>
      {/each}
    </ul>
  </details>
{/if}
