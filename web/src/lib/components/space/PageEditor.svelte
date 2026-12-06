<script lang="ts">
  import { renderMarkdown } from '../../markdown';
  import type { PageDetail } from '../../space-api';
  import Button from '../ui/Button.svelte';

  let {
    page,
    title,
    body,
    saving,
    dirty,
    error,
    conflict,
    pendingProposalCount = 0,
    appliedProposalRevision = null,
    disabled = false,
    onTitleChange,
    onBodyChange,
    onSave,
    onReload,
    onCopyDraft
  }: {
    page: PageDetail | null;
    title: string;
    body: string;
    saving: boolean;
    dirty: boolean;
    error: string;
    conflict: { currentRevision: number; currentBodySha256: string; sourceRunId?: string | null } | null;
    pendingProposalCount?: number;
    appliedProposalRevision?: number | null;
    disabled?: boolean;
    onTitleChange: (value: string) => void;
    onBodyChange: (value: string) => void;
    onSave: () => void;
    onReload: () => void;
    onCopyDraft: () => void;
  } = $props();

  function handleEditorKeydown(event: KeyboardEvent) {
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 's') {
      event.preventDefault();
      event.stopPropagation();
      onSave();
    }
  }

  const preview = $derived(renderMarkdown(body));
</script>

<section class="space-editor" aria-label="Page editor">
  {#if page}
    <header class="space-editor-head">
      <label class="sr-only" for="space-page-title">Page title</label>
      <input
        id="space-page-title"
        class="space-editor-title"
        value={title}
        maxlength="160"
        aria-label="Page title"
        disabled={disabled}
        oninput={event => onTitleChange(event.currentTarget.value)}
      />
      <div class="space-editor-save">
        <span class="space-save-status" role="status">{dirty ? 'Unsaved changes' : 'Saved'}</span>
        <Button variant="primary" size="sm" disabled={!dirty || saving} onclick={onSave}>{saving ? 'Saving…' : 'Save'}</Button>
      </div>
    </header>
    {#if pendingProposalCount > 0}
      <p class="space-proposal-notice" role="status">{pendingProposalCount} pending refresh {pendingProposalCount === 1 ? 'proposal' : 'proposals'} need review. Your editor has not been reloaded.</p>
    {/if}
    {#if appliedProposalRevision !== null}
      <div class="space-applied-notice" role="status">
        <span>A proposal was applied as revision {appliedProposalRevision}. Your open editor and draft were not reloaded.</span>
        <Button variant="secondary" size="sm" onclick={onReload}>Reload current page</Button>
      </div>
    {/if}
    {#if conflict}
      <div class="space-conflict" role="alert">
        <div>
          <strong>Save conflict</strong>
          <p>This page is now revision {conflict.currentRevision}{#if conflict.sourceRunId}, moved by run <code>{conflict.sourceRunId}</code>{/if}. Your draft remains unchanged.</p>
        </div>
        <div class="space-conflict-actions">
          <Button variant="secondary" size="sm" onclick={onReload}>Reload current</Button>
          <Button variant="secondary" size="sm" onclick={onCopyDraft}>Copy my draft</Button>
        </div>
      </div>
    {/if}
    {#if error && !conflict}<p class="space-editor-error" role="alert">{error}</p>{/if}
    <div class="space-editor-panes">
      <label class="space-editor-source">
        <span>Markdown</span>
        <textarea
          aria-label="Markdown editor"
          spellcheck="false"
          value={body}
          disabled={disabled}
          oninput={event => onBodyChange(event.currentTarget.value)}
          onkeydown={handleEditorKeydown}
        ></textarea>
      </label>
      <section class="space-editor-preview" aria-label="Rendered preview">
        <h2>Preview</h2>
        <div class="space-preview markdown">{@html preview}</div>
      </section>
    </div>
  {:else}
    <div class="space-editor-empty">
      <h1>Pages</h1>
      <p>Select a page or create a new one.</p>
    </div>
  {/if}
</section>

<style>
  .space-editor { display: flex; flex-direction: column; min-width: 0; min-height: 0; height: 100%; }
  .space-editor-head { display: flex; align-items: center; gap: 1rem; padding: .65rem .9rem; border-bottom: 1px solid var(--border, rgba(127,127,127,.22)); }
  .space-editor-title { flex: 1; min-width: 0; border: 1px solid transparent; border-radius: .4rem; padding: .4rem .5rem; color: inherit; background: transparent; font: inherit; font-size: 1.1rem; font-weight: 650; }
  .space-editor-title:focus { border-color: var(--border, rgba(127,127,127,.4)); outline: none; }
  .space-editor-save { display: flex; align-items: center; gap: .6rem; }
  .space-save-status { color: var(--text-muted, #888); font-size: .78rem; white-space: nowrap; }
  .space-editor-panes { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 1rem; flex: 1; min-height: 0; padding: .8rem; overflow: auto; }
  .space-editor-source, .space-editor-preview { display: flex; flex-direction: column; min-height: 16rem; min-width: 0; }
  .space-editor-source > span, .space-editor-preview h2 { margin: 0 0 .5rem; color: var(--text-muted, #888); font-size: .78rem; font-weight: 600; }
  .space-editor-source textarea { flex: 1; min-height: 15rem; width: 100%; resize: vertical; box-sizing: border-box; border: 1px solid var(--border, rgba(127,127,127,.24)); border-radius: .5rem; padding: .75rem; color: inherit; background: var(--surface, transparent); font: .88rem/1.55 var(--font-mono, monospace); }
  .space-editor-preview { overflow: auto; }
  .space-preview { min-height: 15rem; overflow-wrap: anywhere; }
  .space-proposal-notice { margin: 0; padding: .45rem .9rem; color: var(--text, inherit); background: color-mix(in srgb, #d9872e 12%, transparent); border-bottom: 1px solid var(--border, rgba(127,127,127,.22)); font-size: .82rem; }
  .space-applied-notice { display: flex; justify-content: space-between; align-items: center; gap: .6rem; padding: .45rem .9rem; color: var(--text, inherit); background: color-mix(in srgb, #268b48 10%, transparent); border-bottom: 1px solid var(--border, rgba(127,127,127,.22)); font-size: .82rem; }
  .space-conflict { display: flex; justify-content: space-between; align-items: center; gap: 1rem; padding: .75rem 1rem; color: var(--text, inherit); background: color-mix(in srgb, #d9872e 13%, transparent); border-bottom: 1px solid var(--border, rgba(127,127,127,.22)); }
  .space-conflict p { margin: .2rem 0 0; font-size: .85rem; }
  .space-conflict-actions { display: flex; gap: .5rem; flex-wrap: wrap; }
  .space-editor-error { padding: 0 1rem; color: var(--danger, #b33); }
  .space-editor-empty { margin: auto; color: var(--text-muted, #888); text-align: center; }
  @media (max-width: 800px) { .space-editor-panes { grid-template-columns: 1fr; } .space-conflict { align-items: flex-start; flex-direction: column; } }
</style>
