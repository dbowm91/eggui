<script lang="ts">
  import { Copy, Download, Pencil, RotateCcw } from '@lucide/svelte';
  import type { Message } from '../../api';
  import { app } from '../../app-state.svelte';
  import { formatRelativeTime } from '../../format';
  import MessageSources from './MessageSources.svelte';

  let { message }: { message: Message } = $props();

  const content = $derived(app.messageContent(message.content_json));
  const attachments = $derived(app.messageAttachments(message.content_json));
  const isAssistant = $derived(message.role === 'assistant');
  const roleLabel = $derived(message.role === 'assistant' ? 'EggUI' : message.role === 'user' ? 'You' : message.role);
</script>

<article
  class="message message--{message.role}"
  id="message-{message.id}"
  aria-label="{roleLabel} message"
>
  <div class="message-meta">
    <span class="message-role">{roleLabel}</span>
    <time class="message-time" datetime={new Date(message.created_at_ms).toISOString()}>
      {formatRelativeTime(message.created_at_ms)}
    </time>
    <div class="message-toolbar">
      <button class="btn btn--ghost btn--sm" type="button" onclick={() => void app.copyMessage(content)}>
        <Copy class="icon-sm" aria-hidden="true" /> Copy
      </button>
      {#if isAssistant}
        <button class="btn btn--ghost btn--sm" type="button" onclick={() => void app.regenerate(message.id)}>
          <RotateCcw class="icon-sm" aria-hidden="true" /> Regenerate
        </button>
      {:else if message.role === 'user'}
        <button class="btn btn--ghost btn--sm" type="button" onclick={() => void app.editPrompt(message.id, content)}>
          <Pencil class="icon-sm" aria-hidden="true" /> Edit
        </button>
      {/if}
    </div>
  </div>

  <div class="message-bubble">
    <div class="markdown" dir="auto">{@html app.renderMessage(content)}</div>
    {#if isAssistant}
      <MessageSources {content} />
    {/if}
    {#if attachments.length}
      <div class="message-attachments">
        {#each attachments as attachment (attachment.attachment_id)}
          <a
            class="attachment-link"
            href="/api/v1/attachments/{encodeURIComponent(attachment.attachment_id)}"
            download={attachment.name ?? undefined}
          >
            {#if attachment.media_type?.startsWith('image/')}
              <img
                src="/api/v1/attachments/{encodeURIComponent(attachment.attachment_id)}"
                alt={attachment.name ?? 'Attached image'}
              />
            {:else}
              <Download class="icon-sm" aria-hidden="true" />
              <span>{attachment.name ?? 'Attached file'}</span>
            {/if}
          </a>
        {/each}
      </div>
    {/if}
  </div>
</article>
