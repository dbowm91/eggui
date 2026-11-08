<script lang="ts">
  import { Dialog } from 'bits-ui';
  import { X } from '@lucide/svelte';
  import { app } from '../../app-state.svelte';
  import {
    credentialLikeContent,
    credentialRefusalMessage,
    memoryContentLimitBytes,
    memoryKindOptions,
    memoryOriginLabels,
    memoryScopeLabels,
    memorySensitivityLabels,
    memoryTitleLimitBytes,
    sensitiveMemoryWarning
  } from '../../memory';
  import Button from '../ui/Button.svelte';
  import { withoutStyle } from '../ui/props';

  const draft = $derived(app.memoryDraft);
  const titleBytes = $derived(new TextEncoder().encode(draft.title).length);
  const contentBytes = $derived(new TextEncoder().encode(draft.content).length);
  const scopeLabel = $derived(draft.scope === 'project' ? app.memoryFolderName(draft.folderId) : memoryScopeLabels.global);
  const credentialDetected = $derived(credentialLikeContent(`${draft.title}\n${draft.content}\n${draft.retrievalKeys}`));
  const originLabel = $derived(memoryOriginLabels[draft.origin]);
  const automaticOrigin = $derived(draft.origin === 'inferred');
  const canSave = $derived(
    !app.memoryEditorSaving
      && app.online
      && (draft.sensitivity !== 'sensitive' || draft.sensitiveConfirmed)
  );

  function chooseScope(scope: 'global' | 'project') {
    app.memoryDraft.scope = scope;
    if (scope === 'global') {
      app.memoryDraft.folderId = '';
    } else if (!app.memoryDraft.folderId) {
      app.memoryDraft.folderId = app.folders[0]?.id ?? '';
    }
  }

  function changeSensitivity(event: Event) {
    const value = (event.currentTarget as HTMLSelectElement).value;
    app.memoryDraft.sensitivity = value === 'sensitive' ? 'sensitive' : 'normal';
    app.memoryDraft.sensitiveConfirmed = false;
  }
</script>

<Dialog.Root
  open={app.memoryEditorOpen}
  onOpenChange={(open) => { if (!open) app.closeMemoryEditor(); }}
>
  <Dialog.Overlay>
    {#snippet child({ props })}
      {@const overlayProps = withoutStyle(props)}
      <div {...overlayProps} class="dialog-overlay"></div>
    {/snippet}
  </Dialog.Overlay>
  <Dialog.Content preventScroll={false}>
    {#snippet child({ props })}
      {@const contentProps = withoutStyle(props)}
      <div {...contentProps} class="dialog-content dialog-content--wide">
        <form onsubmit={(event) => { event.preventDefault(); void app.saveMemory(); }}>
          <div class="dialog-header">
            <div>
              <Dialog.Title class="dialog-title">{draft.id ? 'Edit memory' : 'Add memory'}</Dialog.Title>
              <Dialog.Description class="dialog-description">
                Memories are reference notes you choose to keep. EggUI may include eligible memories in a later response;
                they are never treated as instructions and may be stale.
              </Dialog.Description>
            </div>
            <button class="btn btn--ghost btn--icon btn--sm" type="button" aria-label="Close memory editor" onclick={() => app.closeMemoryEditor()}>
              <X class="icon-sm" aria-hidden="true" />
            </button>
          </div>

          <div class="dialog-body">
            {#if app.memoryEditorError}
              <p class="alert alert--error" role="alert">{app.memoryEditorError}</p>
            {/if}

            {#if draft.id}
              <div class="memory-provenance" aria-label="Memory provenance">
                <span class="badge">{originLabel}</span>
                {#if draft.userEdited}<span class="badge badge--accent">Owner-edited</span>{/if}
                {#if automaticOrigin && !draft.userEdited}
                  <span class="hint">Learned automatically from an eligible chat. Review it before relying on it.</span>
                {/if}
              </div>
              {#if draft.userEdited}
                <p class="hint memory-protected-note" role="note">Owner-edited; protected from automatic supersession.</p>
              {/if}
              <p class="hint">
                Validity, supersession, provenance, and use counts are managed by EggUI and cannot be edited here.
              </p>
            {/if}

            <div class="memory-editor-grid">
              <div class="field field--full">
                <span>Scope</span>
                {#if draft.scopeLocked}
                  <p class="memory-scope-readonly">
                    <span class="badge badge--accent">{memoryScopeLabels[draft.scope]}</span>
                    {#if draft.scope === 'project'}<span>{scopeLabel}</span>{/if}
                  </p>
                  <span class="hint">
                    {draft.id
                      ? 'Scope cannot be changed after a memory is created.'
                      : draft.scope === 'project'
                        ? 'This chat belongs to a project, so memory is saved to that project only. Global memory is not offered here.'
                        : 'This chat is not in a project, so memory is saved to global memory only.'}
                  </span>
                {:else}
                  <div class="segmented" role="group" aria-label="Memory scope">
                    <button
                      type="button"
                      aria-pressed={draft.scope === 'global'}
                      onclick={() => chooseScope('global')}
                    >
                      Global
                    </button>
                    <button
                      type="button"
                      aria-pressed={draft.scope === 'project'}
                      disabled={!app.folders.length}
                      onclick={() => chooseScope('project')}
                    >
                      Project
                    </button>
                  </div>
                  {#if !app.folders.length}
                    <span class="hint">Create a project before adding project memory.</span>
                  {:else if draft.scope === 'project'}
                    <label class="field">
                      <span>Project</span>
                      <select class="select" bind:value={app.memoryDraft.folderId}>
                        {#each app.folders as folder (folder.id)}
                          <option value={folder.id}>{folder.name}</option>
                        {/each}
                      </select>
                    </label>
                  {/if}
                {/if}
              </div>

              <label class="field">
                <span>Kind</span>
                <select class="select" bind:value={app.memoryDraft.kind}>
                  {#each memoryKindOptions as [value, label] (value)}
                    <option value={value}>{label}</option>
                  {/each}
                </select>
              </label>

              <label class="field">
                <span>Sensitivity</span>
                <select class="select" value={draft.sensitivity} onchange={changeSensitivity}>
                  {#each Object.entries(memorySensitivityLabels) as [value, label] (value)}
                    <option value={value}>{label}</option>
                  {/each}
                </select>
              </label>

              <label class="field field--full">
                <span>Title</span>
                <input class="input" bind:value={app.memoryDraft.title} maxlength={memoryTitleLimitBytes} required />
                <span class="hint">{titleBytes.toLocaleString()} / {memoryTitleLimitBytes.toLocaleString()} bytes</span>
              </label>

              <label class="field field--full">
                <span>Memory content</span>
                <textarea class="textarea" bind:value={app.memoryDraft.content} rows="5" maxlength={memoryContentLimitBytes} required></textarea>
                <span class="hint">{contentBytes.toLocaleString()} / {memoryContentLimitBytes.toLocaleString()} bytes. Written in plain text in the local data directory.</span>
              </label>

              <label class="field field--full">
                <span>Retrieval keys <span class="hint">optional</span></span>
                <input class="input" bind:value={app.memoryDraft.retrievalKeys} maxlength="1024" placeholder="Comma-separated terms that should find this memory" />
              </label>

              <label class="field field--full">
                <span>Entities <span class="hint">optional</span></span>
                <input class="input" bind:value={app.memoryDraft.entities} maxlength="1024" placeholder="Names, places, or tools, separated by commas" />
              </label>

              <label class="field">
                <span>Confidence</span>
                <input class="input" type="number" bind:value={app.memoryDraft.confidence} min="0" max="1" step="0.05" />
                <span class="hint">0 to 1.</span>
              </label>

              <label class="field">
                <span>Importance</span>
                <select class="select" bind:value={app.memoryDraft.importance}>
                  <option value={1}>1 · Low</option>
                  <option value={2}>2</option>
                  <option value={3}>3 · Normal</option>
                  <option value={4}>4</option>
                  <option value={5}>5 · High</option>
                </select>
              </label>

              <label class="check-row field--full">
                <input type="checkbox" bind:checked={app.memoryDraft.pinned} />
                <span>Pin this memory so it is preferred when relevant</span>
              </label>
            </div>

            {#if credentialDetected}
              <p class="alert alert--warning" role="alert">{credentialRefusalMessage}</p>
            {/if}

            {#if draft.sensitivity === 'sensitive'}
              <div class="memory-sensitive-panel">
                <p class="alert alert--warning" role="status">{sensitiveMemoryWarning}</p>
                <label class="check-row">
                  <input type="checkbox" bind:checked={app.memoryDraft.sensitiveConfirmed} />
                  <span>I understand and want to store this item as sensitive</span>
                </label>
              </div>
            {/if}

            {#if draft.sourceLabel || draft.sourceExcerpt}
              <div class="memory-source-panel">
                <h3>Source</h3>
                {#if draft.sourceConversationId}
                  <p>From “{draft.sourceLabel ?? 'a chat'}”.</p>
                {:else}
                  <p>Source chat deleted. The retained label is “{draft.sourceLabel ?? 'unavailable'}”.</p>
                {/if}
                {#if draft.sourceExcerpt}
                  <blockquote>{draft.sourceExcerpt}</blockquote>
                {/if}
              </div>
            {/if}
          </div>

          <div class="dialog-footer">
            <Button variant="secondary" onclick={() => app.closeMemoryEditor()}>Cancel</Button>
            <Button variant="primary" type="submit" disabled={!canSave}>
              {app.memoryEditorSaving ? 'Saving…' : draft.id ? 'Save changes' : 'Save memory'}
            </Button>
          </div>
        </form>
      </div>
    {/snippet}
  </Dialog.Content>
</Dialog.Root>
