<script lang="ts">
  import { Tooltip } from 'bits-ui';
  import { CircleStop, Globe2, Image, Paperclip, Send, X } from '@lucide/svelte';
  import { app } from '../../app-state.svelte';
  import { formatBytes } from '../../format';
  import Button from '../ui/Button.svelte';
  import ModelPicker from './ModelPicker.svelte';

  let textarea = $state<HTMLTextAreaElement | undefined>(undefined);
  let dragging = $state(false);
  const webSearchOn = $derived(Boolean(app.conversationDetail?.conversation.model_web_search));

  $effect(() => {
    app.messageDraft;
    if (!textarea) return;
    textarea.style.height = 'auto';
    textarea.style.height = `${Math.min(textarea.scrollHeight, 220)}px`;
  });

  function drop(event: DragEvent) {
    event.preventDefault();
    dragging = false;
    app.dropAttachments(event);
  }
</script>

<form
  class="composer"
  class:is-dragging={dragging}
  onsubmit={(event) => void app.sendMessage(event)}
  ondragover={(event) => { event.preventDefault(); dragging = true; }}
  ondragleave={() => { dragging = false; }}
  ondrop={drop}
>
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
          {#if attachment.media_type.startsWith('image/')}
            <img class="pending-thumb" src="/api/v1/attachments/{encodeURIComponent(attachment.id)}" alt="" />
          {:else}
            <Image class="icon-sm" aria-hidden="true" />
          {/if}
          <span>{attachment.name} · {formatBytes(attachment.bytes)}</span>
          <button type="button" aria-label="Remove {attachment.name}" onclick={() => void app.removePendingAttachment(attachment.id)}>
            <X class="icon-sm" aria-hidden="true" />
          </button>
        </span>
      {/each}
    </div>
  {/if}

  {#each Object.entries(app.uploadProgress) as [name, percent] (name)}
    <p class="hint" role="status">Uploading {name} · {percent}%</p>
  {/each}

  <label class="sr-only" for="message-draft">Message</label>
  <textarea
    id="message-draft"
    class="composer-textarea"
    bind:this={textarea}
    bind:value={app.messageDraft}
    oninput={(event) => app.saveDraft(event)}
    onkeydown={(event) => app.composerKey(event)}
    rows="1"
    maxlength="1000000"
    placeholder="Ask anything…"
    disabled={!app.online}
  ></textarea>

  {#if app.contextBytes > app.contextLimitBytes}
    <p class="field-error composer-limit" role="alert">Context is over the {app.contextTokenLimit.toLocaleString()}-token budget. Shorten or edit this branch before generating.</p>
  {/if}

  <div class="composer-toolbar">
    {#if app.selectedConversationId}
      <input
        id="attachment-input"
        class="sr-only"
        type="file"
        multiple
        accept="image/png,image/jpeg,image/gif,image/webp,application/pdf,text/plain,application/octet-stream"
        aria-label="Attach files"
        onchange={(event) => void app.addAttachments(event)}
        disabled={!app.online || Boolean(app.editingMessageId) || app.pendingAttachments.length >= 8}
      />
      <label class="btn btn--ghost btn--icon btn--sm attach-button" for="attachment-input" title="Attach files">
        <Paperclip class="icon-sm" aria-hidden="true" />
        <span class="sr-only">Attach files</span>
      </label>
    {/if}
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
    <span class="composer-toolbar-spacer"></span>
    {#if app.selectedConversationId}
      <Tooltip.Provider delayDuration={150}>
        <Tooltip.Root>
          <Tooltip.Trigger
            class="context-orb {app.contextBytes > app.contextLimitBytes ? 'is-over' : ''}"
            type="button"
            aria-label="Context usage: {app.contextPercent}% ({app.contextTokens.toLocaleString()} of {app.contextTokenLimit.toLocaleString()} tokens)"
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
              <span class="tooltip-label">Context usage</span>
              <span>{app.contextTokens.toLocaleString()} / {app.contextTokenLimit.toLocaleString()} tokens</span>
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
