<script lang="ts">
  import { Dialog } from 'bits-ui';
  import { HardDrive, RefreshCw, Trash2, X } from '@lucide/svelte';
  import type { LibraryStorage } from '../../api';
  import { libraryStorageFull, libraryStorageRows } from '../../library';
  import Button from '../ui/Button.svelte';
  import { withoutStyle } from '../ui/props';

  type Props = {
    storage: LibraryStorage;
    busy?: boolean;
    onClose: () => void;
    onEmptyTrash: () => void;
    onRemoveUnused: () => void;
  };

  let { storage, busy = false, onClose, onEmptyTrash, onRemoveUnused }: Props = $props();
  const titleId = 'library-storage-title';
  const rows = $derived(libraryStorageRows(storage));
</script>

<Dialog.Root open onOpenChange={value => { if (!value) onClose(); }}>
  <Dialog.Overlay>
    {#snippet child({ props })}
      {@const overlayProps = withoutStyle(props)}
      <div {...overlayProps} class="dialog-overlay"></div>
    {/snippet}
  </Dialog.Overlay>
  <Dialog.Content preventScroll={false} preventOverflowTextSelection={false}>
    {#snippet child({ props })}
      {@const contentProps = withoutStyle(props)}
      <div {...contentProps} class="dialog-content library-storage" aria-labelledby={titleId}>
        <div class="dialog-header">
          <div>
            <Dialog.Title class="dialog-title" id={titleId}>
              <HardDrive class="icon-sm" aria-hidden="true" /> Storage
            </Dialog.Title>
            <p>Files in Library share the same 512-object, 1 GiB attachment store.</p>
          </div>
          <button class="btn btn--ghost btn--icon btn--sm" type="button" aria-label="Close storage" onclick={onClose}>
            <X class="icon-sm" aria-hidden="true" />
          </button>
        </div>
        <div class="dialog-body">
          <dl class="library-storage-list">
            {#each rows as row (row.label)}
              <div><dt>{row.label}</dt><dd>{row.value}</dd></div>
            {/each}
          </dl>
          {#if libraryStorageFull(storage)}
            <p class="field-error" role="alert">Attachment storage is full. Empty the trash or remove unused uploads.</p>
          {/if}
          <p class="hint">
            Trashed files count toward storage until they are deleted forever or 30 days pass.
          </p>
        </div>
        <div class="dialog-footer">
          <Button variant="secondary" size="sm" disabled={busy} onclick={onRemoveUnused}>
            <RefreshCw class="icon-sm" aria-hidden="true" /> Remove unused attachments
          </Button>
          <Button variant="danger" size="sm" disabled={busy} onclick={onEmptyTrash}>
            <Trash2 class="icon-sm" aria-hidden="true" /> Empty trash
          </Button>
        </div>
      </div>
    {/snippet}
  </Dialog.Content>
</Dialog.Root>
