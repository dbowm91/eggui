<script lang="ts">
  import { ArrowUp, CircleStop } from '@lucide/svelte';
  import { app } from '../../app-state.svelte';
  import ModelPicker from '../chat/ModelPicker.svelte';

  /**
   * Space M007: the composer beside the page.
   *
   * It keeps its own text, so a message typed here never becomes the chat
   * composer's draft, and it sends through the ordinary run path.
   */
  let {
    draft,
    onDraftChange,
    onSend,
    onStop = null,
    disabled = false,
    onInputReady = null
  }: {
    draft: string;
    onDraftChange: (value: string) => void;
    onSend: () => void;
    onStop?: (() => void) | null;
    disabled?: boolean;
    onInputReady?: ((element: HTMLTextAreaElement) => void) | null;
  } = $props();

  let textarea = $state<HTMLTextAreaElement | null>(null);
  const busy = $derived(app.isGenerating);

  $effect(() => {
    if (textarea && onInputReady) onInputReady(textarea);
  });

  function handleKeydown(event: KeyboardEvent) {
    if (event.key !== 'Enter' || event.shiftKey) return;
    event.preventDefault();
    if (busy || disabled || !draft.trim()) return;
    onSend();
  }
</script>

<div class="page-composer">
  <label class="page-composer-label" for="page-composer-input">Message the agent about this page</label>
  <textarea
    id="page-composer-input"
    class="page-composer-input"
    rows="3"
    placeholder="Ask for a change to this page…"
    value={draft}
    disabled={disabled}
    oninput={(event) => onDraftChange(event.currentTarget.value)}
    onkeydown={handleKeydown}
    bind:this={textarea}
  ></textarea>
  <div class="page-composer-actions">
    <ModelPicker />
    {#if busy && onStop}
      <button class="btn btn--secondary btn--sm" type="button" disabled={app.stopping} onclick={onStop}>
        <CircleStop size={14} aria-hidden="true" /> {app.stopping ? 'Stopping…' : 'Stop'}
      </button>
    {:else}
      <button class="btn btn--primary btn--sm" type="button" disabled={disabled || busy || !draft.trim()} onclick={onSend}>
        <ArrowUp size={14} aria-hidden="true" /> Send
      </button>
    {/if}
  </div>
</div>

<style>
  .page-composer { display: grid; gap: .35rem; padding: .6rem; border-top: 1px solid var(--border, rgba(127,127,127,.22)); }
  .page-composer-label { color: var(--muted, #a1a1aa); font-size: var(--fs-md); }
  .page-composer-input { width: 100%; box-sizing: border-box; min-height: 4.5rem; padding: .5rem; border: 1px solid var(--border, rgba(127,127,127,.24)); border-radius: .5rem; color: inherit; background: var(--surface, transparent); font: inherit; font-size: var(--fs-base); resize: vertical; }
  .page-composer-input:focus-visible { outline: 2px solid var(--accent, #6c9fff); outline-offset: 1px; }
  .page-composer-actions { display: flex; align-items: center; justify-content: space-between; gap: .5rem; }
</style>
