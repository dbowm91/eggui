<script lang="ts">
  import { app } from '../../app-state.svelte';

  let { title = 'Widget unavailable', message = '', raw = '' }: {
    title?: string;
    message?: string;
    raw?: string;
  } = $props();

  const shown = $derived(raw.slice(0, 8_000));

  function copyRaw() {
    void app.copyMessage(raw);
  }
</script>

<figure class="widget-error" role="group" aria-label={title}>
  <figcaption>
    <span class="widget-kicker">Interactive widget</span>
    <p class="widget-error-title">{title}</p>
  </figcaption>
  {#if message}<p class="widget-error-message">{message}</p>{/if}
  <div class="widget-error-actions">
    <button class="btn btn--ghost btn--sm" type="button" onclick={copyRaw}>Copy widget JSONL</button>
  </div>
  <details class="widget-error-details">
    <summary>Raw widget JSONL</summary>
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <pre class="widget-raw" tabindex="0">{shown}</pre>
  </details>
  {#if raw.length > 8_000}<p class="widget-note">The raw payload is truncated for display.</p>{/if}
</figure>
