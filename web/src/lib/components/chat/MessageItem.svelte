<script lang="ts">
  import { DropdownMenu } from 'bits-ui';
  import { Brain, Copy, Download, Ellipsis, GitBranch, Pencil, RotateCcw, Volume2 } from '@lucide/svelte';
  import type { Message } from '../../api';
  import { app } from '../../app-state.svelte';
  import { formatAbsoluteTimestamp } from '../../format';
  import { toasts } from '../../toasts.svelte';
  import { hasDeepResearchMention, withoutDeepResearchMention } from '../../tools';
  import MemorySources from './MemorySources.svelte';
  import MessageSources from './MessageSources.svelte';
  import ResearchPaperCard from './ResearchPaperCard.svelte';
  import WorkPanel from './WorkPanel.svelte';

  let { message }: { message: Message } = $props();

  const content = $derived(app.messageContent(message.content_json));
  const deepResearch = $derived(message.role === 'user' && (app.messageTools(message.content_json).includes('deepresearch') || hasDeepResearchMention(content)));
  const displayContent = $derived(deepResearch ? withoutDeepResearchMention(content) : content);
  const attachments = $derived(app.messageAttachments(message.content_json));
  const memorySources = $derived(app.messageMemories(message.content_json));
  const researchPaper = $derived(app.messageResearchPaper(message.content_json));
  const work = $derived(app.messageWork(message.content_json));
  const isAssistant = $derived(message.role === 'assistant');
  const roleLabel = $derived(message.role === 'assistant' ? 'Assistant message' : message.role === 'user' ? 'User message' : message.role);
  const timestamp = $derived(formatAbsoluteTimestamp(message.created_at_ms));
</script>

<article
  class="message message--{message.role}"
  id="message-{message.id}"
  aria-label="{roleLabel}"
  title={timestamp}
>
  <time class="sr-only" datetime={new Date(message.created_at_ms).toISOString()}>{timestamp}</time>

  {#if work}
    <WorkPanel
      durationMs={work.duration_ms}
      reasoning={work.reasoning}
      reasoningTruncated={work.reasoning_truncated}
      events={work.events}
      eventsTruncated={work.events_truncated}
    />
  {/if}

  {#if message.role === 'user'}
    <div class="message-toolbar message-toolbar--user">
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

  <div class="message-bubble">
    {#if researchPaper}
      <ResearchPaperCard paper={researchPaper} />
    {:else}
      <div class="markdown" dir="auto">{@html app.renderMessage(displayContent)}</div>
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
      {#if !researchPaper}<MessageSources {content} />{/if}
    </div>
  {:else if message.role === 'user'}
    <div class="message-actions message-actions--user">
      <button
        class="btn btn--ghost btn--icon btn--sm"
        type="button"
        aria-label="Edit message"
        title="Edit message"
        onclick={() => void app.editPrompt(message.id, deepResearch ? `@deepresearch ${displayContent}` : content)}
      >
        <Pencil class="icon-sm" aria-hidden="true" />
      </button>
    </div>
  {/if}
</article>
