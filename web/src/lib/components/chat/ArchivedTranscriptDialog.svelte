<script lang="ts">
  import { Dialog } from 'bits-ui';
  import { untrack } from 'svelte';
  import { X } from '@lucide/svelte';
  import { conversationArchived, type ArchivedMessage } from '../../api';
  import { messageText } from '../../wake-brief';
  import { withoutStyle } from '../ui/props';

  type Props = {
    open: boolean;
    conversationId: string;
    branchId: string;
    onClose: () => void;
  };

  let { open, conversationId, branchId, onClose }: Props = $props();
  let messages = $state<ArchivedMessage[]>([]);
  let loading = $state(false);
  let error = $state('');
  let requestId = 0;
  const titleId = 'archived-transcript-title';

  $effect(() => {
    if (!open || !conversationId) return;
    const currentRequest = ++requestId;
    const id = conversationId;
    const branch = branchId;
    untrack(() => {
      messages = [];
      error = '';
      loading = true;
      void conversationArchived(id, branch || undefined)
        .then(transcript => {
          if (currentRequest === requestId) messages = transcript.messages ?? [];
        })
        .catch(cause => {
          if (currentRequest === requestId) {
            error = cause instanceof Error ? cause.message : 'Archived messages could not be loaded.';
          }
        })
        .finally(() => {
          if (currentRequest === requestId) loading = false;
        });
    });
  });

  function roleLabel(role: string): string {
    return role ? role.replace(/_/g, ' ').replace(/^./, character => character.toUpperCase()) : 'Message';
  }
</script>

<Dialog.Root {open} onOpenChange={value => { if (!value) onClose(); }}>
  <Dialog.Overlay>
    {#snippet child({ props })}
      {@const overlayProps = withoutStyle(props)}
      <div {...overlayProps} class="dialog-overlay"></div>
    {/snippet}
  </Dialog.Overlay>
  <Dialog.Content preventScroll={false} preventOverflowTextSelection={false}>
    {#snippet child({ props })}
      {@const contentProps = withoutStyle(props)}
      <div {...contentProps} class="dialog-content archived-transcript-dialog" aria-labelledby={titleId}>
        <div class="dialog-header">
          <div>
            <Dialog.Title class="dialog-title" id={titleId}>Archived transcript</Dialog.Title>
            <p>Earlier turns from this branch, read-only.</p>
          </div>
          <button class="btn btn--ghost btn--icon btn--sm" type="button" aria-label="Close archived transcript" onclick={onClose}>
            <X class="icon-sm" aria-hidden="true" />
          </button>
        </div>
        <div class="dialog-body archived-transcript-body">
          {#if loading}
            <p class="hint" role="status">Loading archived messages…</p>
          {:else if error}
            <p class="field-error" role="alert">{error}</p>
          {:else if messages.length === 0}
            <p class="hint">No archived messages for this branch.</p>
          {:else}
            <ol class="archived-transcript-list" aria-label="Archived messages">
              {#each messages as message (message.id)}
                <li>
                  <article class="archived-transcript-message">
                    <h3>{roleLabel(message.role)}</h3>
                    <p>{messageText(message.content_json) || 'No text content.'}</p>
                  </article>
                </li>
              {/each}
            </ol>
          {/if}
        </div>
      </div>
    {/snippet}
  </Dialog.Content>
</Dialog.Root>

<style>
  .archived-transcript-dialog { width: min(42rem, calc(100vw - 2rem)); }
  .archived-transcript-body { max-height: min(70vh, 42rem); overflow: auto; }
  .archived-transcript-list { display: grid; gap: .75rem; margin: 0; padding: 0; list-style: none; }
  .archived-transcript-message { border: 1px solid var(--border); border-radius: var(--radius-sm); padding: .75rem; }
  .archived-transcript-message h3 { margin: 0 0 .4rem; font-size: var(--fs-base); text-transform: capitalize; }
  .archived-transcript-message p { margin: 0; white-space: pre-wrap; overflow-wrap: anywhere; }
</style>
