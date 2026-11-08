<script lang="ts">
  import { Copy } from '@lucide/svelte';
  import { app } from '../../app-state.svelte';
  import { formatAbsoluteTimestamp } from '../../format';
  import { incognitoMessageStatusLabel, type IncognitoMessage } from '../../incognito';

  let { message }: { message: IncognitoMessage } = $props();

  const isAssistant = $derived(message.role === 'assistant');
  const roleLabel = $derived(isAssistant ? 'EggUI' : 'You');
</script>

<article class="message message--{message.role}" aria-label="{roleLabel} incognito message">
  <div class="message-meta">
    <span class="message-role">{roleLabel}</span>
    {#if message.status && message.status !== 'complete'}
      <span class="badge badge--warning">{incognitoMessageStatusLabel(message.status)}</span>
    {/if}
    <time class="message-time" datetime={new Date(message.created_at_ms).toISOString()}>
      {formatAbsoluteTimestamp(message.created_at_ms)}
    </time>
  </div>

  <div class="message-bubble">
    <div class="markdown" dir="auto">{@html app.renderMessage(message.text)}</div>
  </div>

  {#if isAssistant}
    <div class="message-actions">
      <button
        class="btn btn--ghost btn--icon btn--sm"
        type="button"
        aria-label="Copy incognito response"
        title="Copy response"
        onclick={() => void app.copyMessage(message.text)}
      >
        <Copy class="icon-sm" aria-hidden="true" />
      </button>
    </div>
  {/if}
</article>
