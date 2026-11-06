<script lang="ts">
  import { CircleStop, Image, Paperclip, Send, X } from '@lucide/svelte';
  import { app } from '../../app-state.svelte';
  import { formatBytes } from '../../format';
  import Button from '../ui/Button.svelte';
  import ModelPicker from './ModelPicker.svelte';

  let textarea = $state<HTMLTextAreaElement | undefined>(undefined);
  let dragging = $state(false);

  $effect(() => {
    app.messageDraft;
    if (!textarea) return;
    textarea.style.height = 'auto';
    textarea.style.height = `${Math.min(textarea.scrollHeight, 260)}px`;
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
    rows="3"
    maxlength="1000000"
    placeholder="Ask anything…"
    disabled={!app.online}
  ></textarea>

  <div class="composer-meta">
    <span class="context-meter" class:is-over={app.contextBytes > app.contextLimitBytes}>
      <progress
        value={Math.min(app.contextBytes, app.contextLimitBytes)}
        max={app.contextLimitBytes}
        aria-label="Selected branch context"
      ></progress>
      {formatBytes(app.contextBytes)} / 900 KiB
    </span>
    {#if app.contextBytes > app.contextLimitBytes}
      <span class="field-error" role="alert">Over limit; shorten or edit this branch before generating.</span>
    {/if}
    {#if app.usage.input !== null || app.usage.output !== null}
      <span class="composer-usage">Usage {app.usage.input ?? '—'} in / {app.usage.output ?? '—'} out</span>
    {/if}
    <span class="composer-hint">Enter to send · Shift+Enter for a new line</span>
  </div>

  <div class="composer-toolbar">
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
    <label class="btn btn--ghost btn--sm" for="attachment-input">
      <Paperclip class="icon-sm" aria-hidden="true" />
      Attach
    </label>
    <ModelPicker />
    <div class="composer-toolbar-spacer"></div>
    {#if app.isGenerating}
      <Button variant="danger" onclick={() => void app.stopGeneration()} disabled={app.stopping}>
        <CircleStop class="icon-sm" aria-hidden="true" />
        {app.stopping ? 'Stopping…' : 'Stop response'}
      </Button>
    {:else}
      <Button variant="primary" type="submit" disabled={!app.canSend}>
        <Send class="icon-sm" aria-hidden="true" />
        {app.editingMessageId ? 'Save edit and generate' : 'Send message'}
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
