<script lang="ts">
  import { app } from '../../app-state.svelte';

  let { title = 'Widget unavailable', message = '', secondaryMessage = '', errors = [], raw = '' }: {
    title?: string;
    message?: string;
    secondaryMessage?: string;
    errors?: string[];
    raw?: string;
  } = $props();

  const MAX_REPAIR_BYTES = 4 * 1024;
  const shown = $derived(raw.slice(0, 8_000));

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

  function copyRaw() {
    void app.copyMessage(raw);
  }

  function askToFix() {
    if (!errors.length) return;
    const prefix = 'The widget has these errors:\n';
    const suffix = '\n\nPlease resend the ui fence with valid JSON.';
    const quotes = errors.map(error => '- ' + error).join('\n');
    const encoder = typeof TextEncoder === 'undefined' ? null : new TextEncoder();
    const fixedBytes = encoder
      ? encoder.encode(prefix + suffix).byteLength
      : prefix.length + suffix.length;
    const draft = prefix + truncateFeedback(quotes, MAX_REPAIR_BYTES - fixedBytes) + suffix;
    app.insertWidgetText(draft, { append: true });
  }
</script>

<figure class="widget-error" role="group" aria-label={title}>
  <figcaption>
    <span class="widget-kicker">Interactive widget</span>
    <p class="widget-error-title">{title}</p>
  </figcaption>
  {#if message}<p class="widget-error-message">{message}</p>{/if}
  {#if secondaryMessage}<p class="widget-note">{secondaryMessage}</p>{/if}
  <div class="widget-error-actions">
    <button class="btn btn--ghost btn--sm" type="button" onclick={copyRaw}>Copy widget JSONL</button>
    {#if errors.length}
      <button class="btn btn--ghost btn--sm" type="button" onclick={askToFix}>Ask the model to fix this widget</button>
    {/if}
  </div>
  <details class="widget-error-details">
    <summary>Raw widget JSONL</summary>
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <pre class="widget-raw" tabindex="0">{shown}</pre>
  </details>
  {#if raw.length > 8_000}<p class="widget-note">The raw payload is truncated for display.</p>{/if}
</figure>
