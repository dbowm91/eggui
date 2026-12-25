<script lang="ts">
  import { DropdownMenu } from 'bits-ui';
  import { Copy, Download, Ellipsis, FilePlus2, GitBranch, Info, Pencil, RotateCcw, Square, Volume2 } from '@lucide/svelte';
  import type { Message } from '../../api';
  import { app } from '../../app-state.svelte';
  import { messageSpeechText } from '../../read-aloud';
  import { readAloud } from '../../read-aloud.svelte';
  import { createPage, type Page } from '../../space-api';
  import { spaceState } from '../../space-state.svelte';
  import { downloadUrl, viewerModeFor } from '../../document-viewer';
  import { formatAbsoluteTimestamp } from '../../format';
  import { toasts } from '../../toasts.svelte';
  import { createSaveAsPageAction, pageRouteHref, saveAsPageBlocked } from './save-as-page';
  import { hasDeepResearchMention, withoutDeepResearchMention } from '../../tools';
  import { DEFAULT_WIDGET_HEIGHT } from '../../plugins';
  import LazyMount from './LazyMount.svelte';
  import MemorySources from './MemorySources.svelte';
  import MessageBody from './MessageBody.svelte';
  import PluginWidget from './PluginWidget.svelte';
  import MessageSources from './MessageSources.svelte';
  import ResearchPaperCard from './ResearchPaperCard.svelte';
  import WorkPanel from './WorkPanel.svelte';
  import CodingResultCard from '../coding/CodingResultCard.svelte';
  import CodingArtifactCard from '../coding/CodingArtifactCard.svelte';
  import DocumentCard from './DocumentCard.svelte';

  let { message }: { message: Message } = $props();

  const content = $derived(app.messageContent(message.content_json));
  const sourceContent = $derived(app.messageSourceText(content));
  const deepResearch = $derived(message.role === 'user' && (app.messageTools(message.content_json).includes('deepresearch') || hasDeepResearchMention(content)));
  const displayContent = $derived(deepResearch ? withoutDeepResearchMention(content) : content);
  const isAssistant = $derived(message.role === 'assistant');
  const attachments = $derived(app.messageAttachments(message.content_json));
  const memorySources = $derived(app.messageMemories(message.content_json));
  const botChat = $derived(Boolean(app.botForConversation(app.currentConversation?.id)));
  const researchPaper = $derived(app.messageResearchPaper(message.content_json));
  const branchAttachments = $derived(app.branchAttachments());
  const researchBundles = $derived(app.messageResearchBundles(message.content_json));
  const pluginWidgets = $derived(message.role === 'assistant' ? app.messageWidgets(message.content_json) : []);
  const gaps = $derived(app.messageGaps(message.content_json));
  const incomplete = $derived(app.messageIncomplete(message.content_json));
  const work = $derived(app.messageWork(message.content_json));
  const hasResearchDetails = $derived(isAssistant && (researchBundles.length > 0 || gaps.length > 0));
  const codingResult = $derived(isAssistant ? app.messageCodingResult(message.content_json) : null);
  const codingArtifacts = $derived(isAssistant ? app.messageCodingArtifacts(message.content_json) : []);
  const documentParts = $derived(isAssistant ? app.messageDocuments(message.content_json) : []);
  const attachmentUsage = $derived(isAssistant ? app.messageAttachmentUsage(message.content_json) : null);
  const attachmentUsageLabel = $derived((() => {
    if (!attachmentUsage) return '';
    const seen = new Set<string>();
    const pages: number[] = [];
    for (const file of attachmentUsage.files) {
      if (seen.has(file.attachment_id)) continue;
      seen.add(file.attachment_id);
      if (file.page_start !== null) pages.push(file.page_start);
      if (file.page_end !== null) pages.push(file.page_end);
    }
    const count = seen.size;
    if (!count) return '';
    const files = `Used ${count} file${count === 1 ? '' : 's'}`;
    if (!pages.length) return files;
    const min = Math.min(...pages);
    const max = Math.max(...pages);
    return `${files} · ${min === max ? `page ${min}` : `pages ${min}–${max}`}`;
  })());
  const roleLabel = $derived(message.role === 'assistant' ? 'Assistant message' : message.role === 'user' ? 'User message' : message.role);
  const timestamp = $derived(formatAbsoluteTimestamp(message.created_at_ms));
  const speechOwner = $derived(`message:${message.id}`);
  const speechActive = $derived(readAloud.isActive(speechOwner));
  const speechError = $derived(readAloud.errorFor(speechOwner));

  // Stop this message's playback when the component unmounts or the message
  // changes. Nothing here starts playback; only the manual button does.
  $effect(() => {
    const owner = speechOwner;
    return () => readAloud.stopOwner(owner);
  });

  let savePagePending = $state(false);
  let savedPage = $state<Page | null>(null);
  // A page tree that is still loading would race the new page: the tree could
  // arrive after the create and miss it, so the action waits for the load.
  const savePageBlocked = $derived(saveAsPageBlocked(savePagePending, spaceState.loading));
  const saveAsPageAction = createSaveAsPageAction(createPage, pending => {
    savePagePending = pending;
  });

  async function saveMessageAsPage() {
    const result = await saveAsPageAction({
      body: app.messageCopyText(content, branchAttachments),
      conversationTitle: app.currentConversation?.title || app.conversationDetail?.conversation.title
    });
    if (result.status === 'created') {
      savedPage = result.page;
    } else if (result.status === 'empty') {
      toasts.error('Cannot save an empty response as a page.');
    } else if (result.status === 'failed') {
      const detail = result.error instanceof Error ? result.error.message.trim() : '';
      toasts.error(detail ? `Could not save page: ${detail}` : 'Could not save page.');
    }
  }
</script>

<article
  class="message message--{message.role}"
  id="message-{message.id}"
  aria-label="{roleLabel}"
  title={timestamp}
>
  <time class="sr-only" datetime={new Date(message.created_at_ms).toISOString()}>{timestamp}</time>

  {#if work || hasResearchDetails}
    <WorkPanel
      durationMs={work?.duration_ms ?? null}
      reasoning={work?.reasoning ?? ''}
      reasoningTruncated={work?.reasoning_truncated ?? false}
      events={work?.events ?? []}
      eventsTruncated={work?.events_truncated ?? false}
      researchBundles={isAssistant ? researchBundles : []}
      gaps={isAssistant ? gaps : []}
    />
  {/if}

  <div class="message-bubble">
    {#if researchPaper}
      <ResearchPaperCard paper={researchPaper} />
    {:else}
      <MessageBody
        source={displayContent}
        messageId={message.id}
        attachments={branchAttachments}
        allowSnapshot={isAssistant && !incomplete}
      />
    {/if}
    {#if isAssistant && codingResult}
      <CodingResultCard result={codingResult} />
    {/if}
    {#if isAssistant && codingArtifacts.length}
      <div class="message-artifacts">
        {#each codingArtifacts as artifact (artifact.artifact_id)}
          <CodingArtifactCard {artifact} />
        {/each}
      </div>
    {/if}
    {#if isAssistant && documentParts.length}
      <div class="message-documents">
        {#each documentParts as part (part.attachment_id)}
          <DocumentCard {part} />
        {/each}
      </div>
    {/if}
    {#if isAssistant && pluginWidgets.length}
      <div class="message-plugins">
        {#each pluginWidgets as widget (widget.widget_id)}
          <LazyMount
            height={DEFAULT_WIDGET_HEIGHT}
            label="Loading plugin widget"
            mountKey={`message:${message.id}:${widget.widget_id}`}
          >
            <PluginWidget {widget} messageId={message.id} />
          </LazyMount>
        {/each}
      </div>
    {/if}
    {#if attachmentUsageLabel}
      <p class="message-usage" role="note" title="Files whose excerpts were sent to the model for this answer.">
        {attachmentUsageLabel}
      </p>
    {/if}
    {#if isAssistant && incomplete}
      <section class="message-notice" aria-label="Response incomplete">
        <p class="message-notice-title">
          <span class="message-notice-icon"><Info class="icon-sm" aria-hidden="true" /></span>
          Response incomplete
        </p>
        <p class="message-notice-text" dir="auto">
          {incomplete.message || 'The response stopped before it completed. Partial text may be shown above.'}
        </p>
        {#if incomplete.code}
          <p class="message-notice-code">{incomplete.code}</p>
        {/if}
      </section>
    {/if}
    {#if isAssistant && savedPage}
      <section class="message-notice" aria-label="Page saved in Pages">
        <p class="message-notice-title">
          <span class="message-notice-icon"><FilePlus2 class="icon-sm" aria-hidden="true" /></span>
          Page saved in Pages
        </p>
        <p class="message-notice-text" dir="auto">
          <a href={pageRouteHref(savedPage.id)}>{savedPage.title}</a> · Revision {savedPage.revision}. This page is in Pages.
        </p>
      </section>
    {/if}
    {#if attachments.length}
      <div class="message-attachments">
        {#each attachments as attachment (attachment.attachment_id)}
          {@const name = attachment.name ?? 'Attached file'}
          {@const href = downloadUrl(attachment.attachment_id)}
          {@const mode = viewerModeFor(name, attachment.media_type)}
          {#if attachment.media_type?.startsWith('image/')}
            <a class="attachment-link" href={href} download={attachment.name ?? undefined}>
              <img src={href} alt={attachment.name ?? 'Attached image'} />
            </a>
          {:else if mode}
            <div class="attachment-controls">
              <button
                class="attachment-link attachment-open"
                type="button"
                aria-label={'Open ' + name}
                onclick={() => app.openDocumentViewer({ attachmentId: attachment.attachment_id, name, page: null })}
              >
                <span aria-hidden="true">Open</span><span>{name}</span>
              </button>
              <a class="attachment-link attachment-download" href={href} download={name} aria-label={'Download ' + name}>
                <Download class="icon-sm" aria-hidden="true" />
                <span>Download</span>
              </a>
            </div>
          {:else}
            <a class="attachment-link" href={href} download={attachment.name ?? undefined} aria-label={'Download ' + name}>
              <Download class="icon-sm" aria-hidden="true" />
              <span>{name}</span>
            </a>
          {/if}
        {/each}
      </div>
    {/if}
    {#if isAssistant}
      <MemorySources items={memorySources} projectChat={Boolean(app.currentConversation?.folder_id)} {botChat} />
    {/if}
  </div>

  {#if isAssistant}
    <div class="message-actions">
      <button
        class="btn btn--ghost btn--icon btn--sm"
        type="button"
        aria-label="Copy response"
        title="Copy response"
        onclick={() => void app.copyMessage(app.messageCopyText(content, branchAttachments))}
      >
        <Copy class="icon-sm" aria-hidden="true" />
      </button>
      <button
        class="btn btn--ghost btn--sm"
        type="button"
        aria-label="Save as page"
        title="Save as page"
        disabled={savePageBlocked}
        onclick={() => void saveMessageAsPage()}
      >
        <FilePlus2 class="icon-sm" aria-hidden="true" />
        Save as page
      </button>
      <button
        class="btn btn--ghost btn--sm"
        type="button"
        aria-label={speechActive ? 'Stop reading' : 'Read aloud'}
        title={speechActive ? 'Stop reading' : 'Read aloud'}
        aria-pressed={speechActive}
        onclick={() => void readAloud.toggle(speechOwner, messageSpeechText(message.content_json))}
      >
        {#if speechActive}
          <Square class="icon-sm" aria-hidden="true" />
          Stop reading
        {:else}
          <Volume2 class="icon-sm" aria-hidden="true" />
          Read aloud
        {/if}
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
            <DropdownMenu.Item class="menu-item" disabled={app.isGenerating || app.submitting} onclick={() => void app.regenerate(message.id)}>
              <RotateCcw class="icon-sm" aria-hidden="true" /> Retry
            </DropdownMenu.Item>
          </DropdownMenu.Content>
        </DropdownMenu.Portal>
      </DropdownMenu.Root>
      {#if !researchPaper}<MessageSources content={sourceContent} />{/if}
    </div>
    {#if speechError}
      <p class="error-text message-read-aloud-error" role="alert">{speechError}</p>
    {/if}
  {:else if message.role === 'user'}
    <div class="message-actions message-actions--user">
      <button
        class="btn btn--ghost btn--icon btn--sm"
        type="button"
        aria-label="Copy message"
        title="Copy message"
        onclick={() => void app.copyMessage(app.messageCopyText(displayContent, branchAttachments))}
      >
        <Copy class="icon-sm" aria-hidden="true" />
      </button>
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

<style>
  .message-read-aloud-error { margin: 5px 0 0; }
  .attachment-controls { display: flex; flex-wrap: wrap; gap: 6px; }
  .attachment-open { display: inline-flex; align-items: center; justify-content: center; gap: 6px; min-width: 24px; min-height: 24px; border: 1px solid var(--border); color: var(--text); cursor: pointer; font: inherit; }
  .attachment-download { display: inline-flex; align-items: center; justify-content: center; gap: 6px; min-width: 24px; min-height: 24px; }
  .message-artifacts,
  .message-documents {
    display: grid;
    gap: 8px;
    margin-top: 10px;
  }

  .message-plugins {
    display: grid;
    gap: 10px;
    margin-top: 12px;
  }

  .message-notice {
    display: grid;
    gap: 5px;
    margin-top: 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: color-mix(in srgb, var(--surface) 72%, transparent);
    padding: 10px 12px;
  }

  .message-notice-title {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0;
    color: var(--text);
    font-size: var(--fs-base);
    font-weight: 600;
  }

  .message-notice-icon {
    display: flex;
    flex: 0 0 auto;
    color: var(--muted);
  }

  .message-notice-text {
    margin: 0;
    color: var(--muted);
    font-size: var(--fs-base);
    line-height: 1.5;
    overflow-wrap: anywhere;
  }

  .message-notice-code {
    margin: 0;
    color: var(--faint);
    font: var(--fs-md)/1.4 var(--font-mono);
    overflow-wrap: anywhere;
  }
</style>
