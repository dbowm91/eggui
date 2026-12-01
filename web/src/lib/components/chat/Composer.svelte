<script lang="ts">
  import { flushSync } from 'svelte';
  import { DropdownMenu, Popover, Tooltip } from 'bits-ui';
  import { ChevronDown, CircleStop, Globe2, Image, LibraryBig, Paperclip, Plus, Send, Telescope, X } from '@lucide/svelte';
  import { app } from '../../app-state.svelte';
  import type { Attachment } from '../../api';
  import { formatBytes } from '../../format';
  import { composerTools, filterTools, mentionAt, toolMention, type ComposerTool } from '../../tools';
  import { deepResearchAvailable } from '../../eggsearch-capabilities';
  import Button from '../ui/Button.svelte';
  import ModelPicker from './ModelPicker.svelte';
  import AddFromLibraryDialog from './AddFromLibraryDialog.svelte';

  let textarea = $state<HTMLTextAreaElement | undefined>(undefined);
  let fileInput = $state<HTMLInputElement | undefined>(undefined);
  let dragging = $state(false);
  let toolMenuOpen = $state(false);
  let thinkingOpen = $state(false);
  let libraryOpen = $state(false);
  let mention = $state<{ start: number; query: string } | null>(null);
  let mentionIndex = $state(0);
  const webSearchOn = $derived(Boolean(app.conversationDetail?.conversation.model_web_search));
  const mentionTools = $derived(mention ? filterTools(mention.query) : []);
  const documentAccept = 'text/plain,text/markdown,text/csv,text/tab-separated-values,application/json,application/pdf,application/vnd.openxmlformats-officedocument.wordprocessingml.document,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet,application/vnd.openxmlformats-officedocument.presentationml.presentation,application/octet-stream,.txt,.md,.markdown,.csv,.tsv,.json,.pdf,.docx,.xlsx,.pptx';
  const imageAccept = 'image/png,image/jpeg,image/gif,image/webp,.png,.jpg,.jpeg,.gif,.webp';
  const attachmentAccept = $derived(app.canAttachImages ? `${documentAccept},${imageAccept}` : documentAccept);

  $effect(() => {
    app.messageDraft;
    if (!textarea) return;
    textarea.style.height = 'auto';
    textarea.style.height = `${Math.min(textarea.scrollHeight, 220)}px`;
  });

  const extractableKinds = new Set(['pdf', 'text', 'docx', 'xlsx']);

  function attachmentState(attachment: Attachment): {
    label: string;
    title: string;
    retry: boolean;
  } {
    const kind = attachment.kind ?? '';
    if (kind.startsWith('image_') || attachment.media_type.startsWith('image/')) {
      return {
        label: 'Stored',
        title: 'Images are sent to capable models and are not text-extracted.',
        retry: false
      };
    }
    const extraction = attachment.extraction ?? null;
    if (!extraction) {
      if (extractableKinds.has(kind)) {
        return {
          label: 'Reading…',
          title: 'Extracting text locally. Large documents stop at 20 seconds.',
          retry: false
        };
      }
      return { label: 'Stored', title: 'The file is stored locally.', retry: false };
    }
    if (extraction.state === 'ready') {
      const pages = extraction.page_count;
      let title = `${extraction.char_count.toLocaleString()} characters in ${extraction.chunk_count} chunk${extraction.chunk_count === 1 ? '' : 's'}.`;
      if (extraction.truncated) title += ' Extraction was truncated at the milestone limit.';
      if (pages > 0 && extraction.char_count < pages * 40) {
        title += ' Very little text was found; this PDF may be scanned.';
      }
      return {
        label: pages > 0 ? `${pages} page${pages === 1 ? '' : 's'}` : 'Ready',
        title,
        retry: false
      };
    }
    if (extraction.state === 'text_unavailable') {
      return {
        label: 'No text layer',
        title: 'This file has no extractable text. OCR is not available in this milestone.',
        retry: false
      };
    }
    if (extraction.state === 'failed') {
      return {
        label: "Couldn't read text",
        title: `Extraction failed (${extraction.error_code ?? 'unknown error'}). Retry after checking the file.`,
        retry: true
      };
    }
    return {
      label: 'Not extractable',
      title: 'This format is stored as an opaque download in this milestone.',
      retry: false
    };
  }

  function chooseThinkingLevel(level: string) {
    app.setThinkingLevel(level);
    thinkingOpen = false;
  }

  function drop(event: DragEvent) {
    event.preventDefault();
    dragging = false;
    app.dropAttachments(event);
  }

  function toolStatus(tool: ComposerTool): { available: boolean; reason: string } {
    if (tool.kind === 'research') {
      if (!app.online) return { available: false, reason: 'The local server is offline.' };
      if (app.isGenerating) return { available: false, reason: 'Wait for the current response.' };
      if (!app.webSearchEnabled) return { available: false, reason: 'Web search is turned off in Settings.' };
      if (!app.eggsearchEnabled) return { available: false, reason: app.eggsearchMessage || 'Eggsearch is unavailable.' };
      if (!deepResearchAvailable(app.eggsearchTools)) {
        return { available: false, reason: 'This Eggsearch version does not expose multi-source research tools.' };
      }
      if (app.conversationDetail && !app.conversationDetail.conversation.model_web_search) {
        return { available: false, reason: 'Web search is turned off for this chat.' };
      }
      return { available: true, reason: tool.description };
    }
    if (!app.online) return { available: false, reason: 'The local server is offline.' };
    if (app.editingMessageId) return { available: false, reason: 'Attachments are unavailable while editing.' };
    if (app.attachmentChipsFull) return { available: false, reason: 'Remove a file before adding more.' };
    return { available: true, reason: tool.description };
  }

  function updateMention() {
    if (!textarea) return;
    const found = mentionAt(app.messageDraft, textarea.selectionStart ?? app.messageDraft.length);
    mention = found;
    if (found) mentionIndex = 0;
  }

  function insertTool(tool: ComposerTool) {
    if (tool.kind === 'attachment') {
      if (mention) removeMentionText();
      mention = null;
      toolMenuOpen = false;
      fileInput?.click();
      return;
    }
    const element = textarea;
    const value = app.messageDraft;
    const start = mention?.start ?? element?.selectionStart ?? value.length;
    const end = mention ? (element?.selectionStart ?? start) : (element?.selectionEnd ?? start);
    const before = value.slice(0, start);
    const after = value.slice(end).replace(/^\s+/, '');
    const spacer = before && !/\s$/.test(before) ? ' ' : '';
    const next = `${before}${spacer}${toolMention(tool)}${after}`;
    const caret = before.length + spacer.length + toolMention(tool).length;
    flushSync(() => {
      app.messageDraft = next;
      mention = null;
      toolMenuOpen = false;
    });
    app.saveDraftValue(next);
    if (element) {
      element.focus();
      element.setSelectionRange(caret, caret);
    }
  }

  function removeMentionText() {
    if (!mention || !textarea) return;
    const cursor = textarea.selectionStart ?? app.messageDraft.length;
    const next = `${app.messageDraft.slice(0, mention.start)}${app.messageDraft.slice(cursor)}`;
    app.messageDraft = next;
    app.saveDraftValue(next);
    mention = null;
  }

  function chooseMention(index: number) {
    const tool = mentionTools[index];
    if (!tool) return;
    if (!toolStatus(tool).available) return;
    insertTool(tool);
  }

  function handleKeydown(event: KeyboardEvent) {
    if (mention) {
      if (event.key === 'ArrowDown') {
        event.preventDefault();
        mentionIndex = Math.min(mentionIndex + 1, Math.max(mentionTools.length - 1, 0));
        return;
      }
      if (event.key === 'ArrowUp') {
        event.preventDefault();
        mentionIndex = Math.max(mentionIndex - 1, 0);
        return;
      }
      if ((event.key === 'Enter' || event.key === 'Tab') && mentionTools.length) {
        event.preventDefault();
        chooseMention(mentionIndex);
        return;
      }
      if (event.key === 'Escape') {
        event.preventDefault();
        mention = null;
        return;
      }
    }
    app.composerKey(event);
  }
</script>

<form
  class="composer"
  class:is-dragging={dragging}
  onsubmit={(event) => {
    mention = null;
    toolMenuOpen = false;
    void app.sendMessage(event);
  }}
  ondragover={(event) => { event.preventDefault(); event.stopPropagation(); dragging = true; }}
  ondragleave={(event) => { event.stopPropagation(); dragging = false; }}
  ondrop={(event) => { event.stopPropagation(); drop(event); }}
  onpaste={(event) => app.pasteAttachments(event)}
>
  {#if mention}
    <div class="composer-tool-picker" role="listbox" aria-label="Tools" id="composer-tool-list">
      <p class="tool-picker-label">Tools</p>
      {#each mentionTools as tool, index (tool.id)}
        {@const status = toolStatus(tool)}
        <button
          class="tool-picker-item"
          class:is-active={index === mentionIndex}
          id="composer-tool-{tool.id}"
          type="button"
          role="option"
          aria-selected={index === mentionIndex}
          disabled={!status.available}
          onmousedown={(event) => event.preventDefault()}
          onclick={() => insertTool(tool)}
          onmousemove={() => (mentionIndex = index)}
        >
          <span class="tool-picker-icon">
            {#if tool.kind === 'research'}<Telescope class="icon-sm" aria-hidden="true" />{:else}<Paperclip class="icon-sm" aria-hidden="true" />{/if}
          </span>
          <span class="tool-picker-copy">
            <strong>{tool.label}</strong>
            <small>{status.available ? tool.description : status.reason}</small>
          </span>
          <span class="tool-picker-mention">@{tool.mention}</span>
        </button>
      {/each}
      {#if !mentionTools.length}
        <p class="hint tool-picker-empty">No tools match “{mention.query}”.</p>
      {/if}
    </div>
  {/if}

  {#if app.editingMessageId}
    <div class="composer-edit">
      <span>Editing a previous prompt</span>
      <button class="btn btn--ghost btn--sm" type="button" onclick={() => app.cancelEdit()}>Cancel edit</button>
    </div>
  {/if}

  {#if app.pendingAttachments.length}
    <div class="composer-attachments" aria-label="Pending attachments">
      {#each app.pendingAttachments as attachment (attachment.id)}
        <span class="attachment-chip">
          {#if (attachment.kind ?? '').startsWith('image_') || attachment.media_type.startsWith('image/')}
            <img class="pending-thumb" src="/api/v1/attachments/{encodeURIComponent(attachment.id)}" alt="" />
          {:else}
            <Image class="icon-sm" aria-hidden="true" />
          {/if}
          <span>{attachment.name} · {formatBytes(attachment.bytes)}</span>
          <span
            class="attachment-state attachment-state--{attachment.extraction?.state ?? (attachmentState(attachment).label === 'Reading…' ? 'reading' : 'stored')}"
            title={attachmentState(attachment).title}
          >{attachmentState(attachment).label}</span>
          {#if attachmentState(attachment).retry}
            <button
              class="link-button"
              type="button"
              aria-label="Retry reading {attachment.name}"
              onclick={() => void app.retryAttachmentExtraction(attachment.id)}
            >Retry</button>
          {/if}
          {#if attachment.source === 'library'}
            <span class="attachment-state" title="Reusing a file already saved in Library. Removing this chip does not delete it.">Saved</span>
          {/if}
          <button type="button" aria-label="Remove {attachment.name}" onclick={() => void app.removePendingAttachment(attachment.id)}>
            <X class="icon-sm" aria-hidden="true" />
          </button>
        </span>
      {/each}
    </div>
  {/if}

  {#each app.attachmentUploads as upload (upload.id)}
    <div class="hint attachment-upload" role="status">
      <span>
        {#if upload.status === 'failed'}
          {upload.name}: {upload.error}
        {:else if upload.status === 'reading'}
          Reading {upload.name}…
        {:else}
          Uploading {upload.name} · {upload.percent}%
        {/if}
      </span>
      {#if upload.status === 'failed'}
        <button class="link-button" type="button" onclick={() => void app.retryUpload(upload.id)}>Retry</button>
        <button class="link-button" type="button" onclick={() => app.dismissUpload(upload.id)}>Dismiss</button>
      {:else}
        <button class="link-button" type="button" onclick={() => app.abortUpload(upload.id)}>Cancel</button>
      {/if}
    </div>
  {/each}

  {#if !app.canAttachImages && app.pendingAttachments.some(item => (item.kind ?? '').startsWith('image_') || item.media_type.startsWith('image/'))}
    <p class="hint" role="alert">This model does not accept images. Remove the image or choose another model.</p>
  {/if}

  <label class="sr-only" for="message-draft">Message</label>
  <textarea
    id="message-draft"
    class="composer-textarea"
    bind:this={textarea}
    bind:value={app.messageDraft}
    oninput={(event) => { app.saveDraft(event); updateMention(); }}
    onkeydown={handleKeydown}
    onclick={updateMention}
    onkeyup={(event) => { if (['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)) updateMention(); }}
    rows="1"
    maxlength="1000000"
    placeholder="Ask anything…"
    disabled={!app.online}
    aria-autocomplete="list"
    aria-haspopup="listbox"
    aria-controls={mention ? 'composer-tool-list' : undefined}
    aria-activedescendant={mention && mentionTools[mentionIndex] ? `composer-tool-${mentionTools[mentionIndex].id}` : undefined}
  ></textarea>

  {#if app.messageDraftOverLimit}
    <p class="hint composer-limit" role="alert">This message exceeds the {formatBytes(app.maxMessageBytes)} limit. Shorten it before sending.</p>
  {:else if app.contextKnown && app.contextBytes > app.contextLimitBytes}
    <p class="hint composer-limit">The {app.contextMeasure} context is over its budget; earlier turns will be summarized automatically.</p>
  {/if}

  <div class="composer-toolbar">
    <input
      id="attachment-input"
      class="sr-only"
      bind:this={fileInput}
      type="file"
      multiple
      accept={attachmentAccept}
      aria-label="Attach files"
      onchange={(event) => void app.addAttachments(event)}
      disabled={!app.online || Boolean(app.editingMessageId) || app.attachmentChipsFull}
    />
    <DropdownMenu.Root bind:open={toolMenuOpen}>
      <DropdownMenu.Trigger
        class="btn btn--ghost btn--icon btn--sm tool-menu-trigger"
        aria-label="Tools and attachments"
        title="Tools and attachments"
        disabled={!app.online || app.isGenerating}
      >
        <Plus class="icon-sm" aria-hidden="true" />
      </DropdownMenu.Trigger>
      <DropdownMenu.Content class="menu-content tool-menu" side="top" sideOffset={8} align="start">
        <DropdownMenu.Group>
          <DropdownMenu.GroupHeading class="menu-label">Tools</DropdownMenu.GroupHeading>
          {#each composerTools as tool (tool.id)}
            {@const status = toolStatus(tool)}
            <DropdownMenu.Item
              class="menu-item tool-menu-item"
              disabled={!status.available}
              onclick={() => insertTool(tool)}
            >
              <span class="tool-menu-icon">
                {#if tool.kind === 'research'}<Telescope class="icon-sm" aria-hidden="true" />{:else}<Paperclip class="icon-sm" aria-hidden="true" />{/if}
              </span>
              <span class="tool-menu-copy">
                <strong>{tool.label}</strong>
                <small>{status.available ? tool.description : status.reason}</small>
              </span>
              {#if tool.kind === 'research'}<kbd>@{tool.mention}</kbd>{/if}
            </DropdownMenu.Item>
          {/each}
        </DropdownMenu.Group>
        <DropdownMenu.Separator class="menu-separator" />
        <DropdownMenu.Item
          class="menu-item tool-menu-item"
          disabled={!app.online || Boolean(app.editingMessageId) || app.attachmentChipsFull}
          onclick={() => { toolMenuOpen = false; libraryOpen = true; }}
        >
          <span class="tool-menu-icon"><LibraryBig class="icon-sm" aria-hidden="true" /></span>
          <span class="tool-menu-copy">
            <strong>Add from library</strong>
            <small>Reuse a saved file without uploading it again.</small>
          </span>
        </DropdownMenu.Item>
      </DropdownMenu.Content>
    </DropdownMenu.Root>
    {#if app.eggsearchEnabled && app.webSearchEnabled && app.selectedConversationId}
      <button
        class="btn btn--ghost btn--sm web-toggle"
        class:is-active={webSearchOn}
        type="button"
        aria-pressed={webSearchOn}
        aria-label={webSearchOn ? 'Disable web search for this conversation' : 'Enable web search for this conversation'}
        title={webSearchOn ? 'Web search is on for this conversation' : 'Let the model search the web for this conversation'}
        disabled={app.isGenerating}
        onclick={() => void app.toggleModelWebSearch(!webSearchOn)}
      >
        <Globe2 class="icon-sm" aria-hidden="true" />
        <span class="web-toggle-label">Web search</span>
      </button>
    {/if}
    <ModelPicker />
    {#if app.selectedThinkingLevels.length}
      <div class="thinking-control">
        <Popover.Root bind:open={thinkingOpen}>
          <Popover.Trigger
            class="btn btn--ghost btn--sm model-picker-trigger thinking-picker-trigger"
            aria-label="Thinking level: {app.selectedThinkingLevel || 'Default'}"
            disabled={app.isGenerating}
          >
            <span>{app.selectedThinkingLevel || 'Default'}</span>
            <ChevronDown class="icon-sm" aria-hidden="true" />
          </Popover.Trigger>
          <Popover.Portal>
            <Popover.Content
              class="popover-content model-picker-content thinking-picker-content"
              side="top"
              sideOffset={8}
              align="start"
              preventScroll={false}
            >
              <div class="model-picker-list thinking-picker-list" role="listbox" aria-label="Thinking levels">
                <button
                  class="model-option"
                  type="button"
                  role="option"
                  aria-selected={!app.selectedThinkingLevel}
                  disabled={app.isGenerating}
                  onclick={() => chooseThinkingLevel('')}
                >
                  <span>Default</span>
                  {#if !app.selectedThinkingLevel}<span class="model-option-check" aria-hidden="true">✓</span>{/if}
                </button>
                {#each app.selectedThinkingLevels as level (level)}
                  <button
                    class="model-option"
                    type="button"
                    role="option"
                    aria-selected={app.selectedThinkingLevel === level}
                    disabled={app.isGenerating}
                    onclick={() => chooseThinkingLevel(level)}
                  >
                    <span>{level}</span>
                    {#if app.selectedThinkingLevel === level}<span class="model-option-check" aria-hidden="true">✓</span>{/if}
                  </button>
                {/each}
              </div>
            </Popover.Content>
          </Popover.Portal>
        </Popover.Root>
      </div>
    {/if}
    <span class="composer-toolbar-spacer"></span>
    {#if app.selectedConversationId && app.contextKnown}
      <Tooltip.Provider delayDuration={150}>
        <Tooltip.Root>
          <Tooltip.Trigger
            class="context-orb {app.contextBytes > app.contextLimitBytes ? 'is-over' : ''}"
            type="button"
            aria-label="{app.contextMeasure === 'composed' ? 'Composed' : 'Assembled'} context: {formatBytes(app.contextBytes)} / {formatBytes(app.contextLimitBytes)}"
          >
            <svg class="context-orb-ring" viewBox="0 0 36 36" aria-hidden="true">
              <circle class="context-orb-track" cx="18" cy="18" r="15.5" pathLength="100" />
              <circle
                class="context-orb-value-ring"
                cx="18"
                cy="18"
                r="15.5"
                pathLength="100"
                stroke-dasharray="{app.contextPercent} 100"
              />
            </svg>
            <span class="context-orb-percent">{app.contextPercent}%</span>
          </Tooltip.Trigger>
          <Tooltip.Portal>
            <Tooltip.Content class="tooltip-content" role="tooltip" side="top" sideOffset={8}>
              <span class="tooltip-label">{app.contextMeasure === 'composed' ? 'Composed' : 'Assembled'} context</span>
              <span>{formatBytes(app.contextBytes)} / {formatBytes(app.contextLimitBytes)}</span>
            </Tooltip.Content>
          </Tooltip.Portal>
        </Tooltip.Root>
      </Tooltip.Provider>
    {/if}
    {#if app.isGenerating}
      <Button
        variant="danger"
        size="icon"
        label={app.stopping ? 'Stopping response' : 'Stop response'}
        title={app.stopping ? 'Stopping…' : 'Stop response'}
        class="send-button"
        onclick={() => void app.stopGeneration()}
        disabled={app.stopping}
      >
        <CircleStop class="icon" aria-hidden="true" />
      </Button>
    {:else}
      <Button
        variant="primary"
        type="submit"
        size="icon"
        label={app.editingMessageId ? 'Save edit and generate' : 'Send message'}
        title={app.editingMessageId ? 'Save edit and generate' : 'Send message'}
        class="send-button"
        disabled={!app.canSend}
      >
        <Send class="icon" aria-hidden="true" />
      </Button>
    {/if}
  </div>

  {#if !app.connections.length}
    <p class="hint composer-connect">
      No model connection configured. <a href="#/connections">Open connections</a> before sending.
    </p>
  {:else if !app.selectedModelId}
    <p class="hint composer-connect">Choose a model to send this message.</p>
  {/if}
</form>

<AddFromLibraryDialog
  open={libraryOpen}
  pendingCount={app.pendingAttachments.length}
  onClose={() => (libraryOpen = false)}
  onAttach={(assets) => app.addLibraryAttachments(assets)}
/>
