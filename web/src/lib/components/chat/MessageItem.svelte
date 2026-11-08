<script lang="ts">
  import { DropdownMenu } from 'bits-ui';
  import { Brain, Copy, Download, Ellipsis, GitBranch, Pencil, RotateCcw, Volume2 } from '@lucide/svelte';
  import type { Message } from '../../api';
  import { app } from '../../app-state.svelte';
  import { formatRelativeTime } from '../../format';
  import { toasts } from '../../toasts.svelte';
  import { hasDeepResearchMention, withoutDeepResearchMention } from '../../tools';
  import MemorySources from './MemorySources.svelte';
  import MessageSources from './MessageSources.svelte';

  let { message }: { message: Message } = $props();

  const content = $derived(app.messageContent(message.content_json));
  const deepResearch = $derived(message.role === 'user' && (app.messageTools(message.content_json).includes('deepresearch') || hasDeepResearchMention(content)));
  const displayContent = $derived(deepResearch ? withoutDeepResearchMention(content) : content);
  const attachments = $derived(app.messageAttachments(message.content_json));
  const memorySources = $derived(app.messageMemories(message.content_json));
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
    {#if deepResearch}<span class="badge badge--accent">Deep research</span>{/if}
    <time class="message-time" datetime={new Date(message.created_at_ms).toISOString()}>
      {formatRelativeTime(message.created_at_ms)}
    </time>
    {#if message.role === 'user'}
      <div class="message-toolbar">
        <button class="btn btn--ghost btn--sm" type="button" onclick={() => void app.editPrompt(message.id, deepResearch ? `@deepresearch ${displayContent}` : content)}>
          <Pencil class="icon-sm" aria-hidden="true" /> Edit
        </button>
        <button
          class="btn btn--ghost btn--sm"
          type="button"
          title={app.memoryEnabled ? 'Save a memory from this message' : 'Memory is paused in Settings'}
          disabled={!app.memoryEnabled}
          onclick={() => app.rememberMessage(message.id)}
        >
          <Brain class="icon-sm" aria-hidden="true" /> Remember this
        </button>
      </div>
    {/if}
  </div>

  <div class="message-bubble">
    <div class="markdown" dir="auto">{@html app.renderMessage(displayContent)}</div>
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
    {#if isAssistant}
      <MemorySources items={memorySources} projectChat={Boolean(app.currentConversation?.folder_id)} />
    {/if}
  </div>

  {#if isAssistant}
    <div class="message-actions">
      <button
        class="btn btn--ghost btn--icon btn--sm"
        type="button"
        aria-label="Copy response"
        title="Copy response"
        onclick={() => void app.copyMessage(content)}
      >
        <Copy class="icon-sm" aria-hidden="true" />
      </button>
      <button
        class="btn btn--ghost btn--icon btn--sm"
        type="button"
        aria-label="Read aloud (coming soon)"
        title="Read aloud (coming soon)"
        onclick={() => toasts.info('Text-to-speech is coming soon.')}
      >
        <Volume2 class="icon-sm" aria-hidden="true" />
      </button>
      <DropdownMenu.Root>
        <DropdownMenu.Trigger class="btn btn--ghost btn--icon btn--sm" aria-label="Response actions" title="Response actions">
          <Ellipsis class="icon-sm" aria-hidden="true" />
        </DropdownMenu.Trigger>
        <DropdownMenu.Portal>
          <DropdownMenu.Content class="menu-content" sideOffset={6} align="end">
            <DropdownMenu.Item class="menu-item" disabled={app.isGenerating} onclick={() => void app.branchInNewChat(message.id)}>
              <GitBranch class="icon-sm" aria-hidden="true" /> Branch in new chat
            </DropdownMenu.Item>
            <DropdownMenu.Item class="menu-item" disabled={app.isGenerating} onclick={() => void app.regenerate(message.id)}>
              <RotateCcw class="icon-sm" aria-hidden="true" /> Retry
            </DropdownMenu.Item>
          </DropdownMenu.Content>
        </DropdownMenu.Portal>
      </DropdownMenu.Root>
      <MessageSources {content} />
    </div>
  {/if}
</article>
