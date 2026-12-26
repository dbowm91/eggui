<script lang="ts">
  import { Dialog } from 'bits-ui';
  import { untrack } from 'svelte';
  import { File, FileText, FileSpreadsheet, Presentation, Search, X } from '@lucide/svelte';
  import { libraryAssets, type LibraryAsset } from '../../api';
  import {
    libraryAssetMeta,
    libraryRemainingSlots,
    librarySelectionOverflows
  } from '../../library';
  import Button from '../ui/Button.svelte';
  import { withoutStyle } from '../ui/props';

  type Props = {
    open: boolean;
    pendingCount: number;
    onClose: () => void;
    onAttach: (assets: LibraryAsset[]) => void;
  };

  let { open, pendingCount, onClose, onAttach }: Props = $props();

  let query = $state('');
  let assets = $state<LibraryAsset[]>([]);
  let selected = $state<string[]>([]);
  let loading = $state(false);
  let error = $state('');
  let timer: ReturnType<typeof setTimeout> | undefined;
  let loadToken = 0;
  const titleId = 'add-from-library-title';

  const remaining = $derived(libraryRemainingSlots(pendingCount));
  const overflow = $derived(librarySelectionOverflows(pendingCount, selected.length));

  async function load() {
    const token = ++loadToken;
    loading = true;
    error = '';
    try {
      const result = await libraryAssets({ query: query.trim() || undefined, limit: 30 });
      if (loadToken !== token) return;
      assets = result;
    } catch (cause) {
      if (loadToken !== token) return;
      error = cause instanceof Error ? cause.message : 'Library could not be loaded.';
    } finally {
      if (loadToken === token) loading = false;
    }
  }

  function clearPendingSearch() {
    if (timer) {
      clearTimeout(timer);
      timer = undefined;
    }
  }

  $effect(() => {
    if (!open) {
      // Closed: invalidate any in-flight load and drop a pending debounce.
      loadToken += 1;
      clearPendingSearch();
      return;
    }
    untrack(() => {
      selected = [];
      query = '';
      clearPendingSearch();
      void load();
    });
    return () => {
      // Unmounting or closing must not let a late answer repaint the picker
      // or let a pending debounce fire after the dialog went away.
      loadToken += 1;
      clearPendingSearch();
    };
  });

  function onSearch(event: Event) {
    query = (event.currentTarget as HTMLInputElement).value;
    clearPendingSearch();
    timer = setTimeout(() => {
      timer = undefined;
      void load();
    }, 200);
  }

  function toggle(id: string) {
    selected = selected.includes(id) ? selected.filter(value => value !== id) : [...selected, id];
  }

  function attach() {
    const chosen = assets.filter(asset => selected.includes(asset.id));
    if (!chosen.length || overflow) return;
    onAttach(chosen.slice(0, remaining));
    onClose();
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
      <div {...contentProps} class="dialog-content library-picker" aria-labelledby={titleId}>
        <div class="dialog-header">
          <div>
            <Dialog.Title class="dialog-title" id={titleId}>Add from library</Dialog.Title>
            <p>Attach a saved file without uploading it again. {remaining} of 8 slots available.</p>
          </div>
          <button class="btn btn--ghost btn--icon btn--sm" type="button" aria-label="Close library picker" onclick={onClose}>
            <X class="icon-sm" aria-hidden="true" />
          </button>
        </div>
        <div class="dialog-body library-picker-body">
          <label class="library-search">
            <span class="sr-only">Search Library files</span>
            <Search class="icon-sm" aria-hidden="true" />
            <input type="search" placeholder="Search saved files…" value={query} oninput={onSearch} />
          </label>
          {#if loading}
            <p class="hint" role="status">Loading saved files…</p>
          {:else if error}
            <p class="field-error" role="alert">{error}</p>
          {:else if assets.length === 0}
            <p class="hint">{query.trim() ? 'No saved files match that search.' : 'No saved files yet. Files you send in a chat appear here.'}</p>
          {:else}
            <ul class="library-picker-list" aria-label="Saved files">
              {#each assets as asset (asset.id)}
                <li>
                  <label class="library-picker-row">
                    <input
                      type="checkbox"
                      checked={selected.includes(asset.id)}
                      onchange={() => toggle(asset.id)}
                    />
                    <span class="library-picker-icon" aria-hidden="true">
                      {#if asset.kind === 'pdf'}
                        <FileText class="icon-sm" />
                      {:else if asset.kind === 'spreadsheet'}
                        <FileSpreadsheet class="icon-sm" />
                      {:else if asset.kind === 'presentation'}
                        <Presentation class="icon-sm" />
                      {:else}
                        <File class="icon-sm" />
                      {/if}
                    </span>
                    <span class="library-picker-copy">
                      <span class="library-picker-title">{asset.title}</span>
                      <span class="library-picker-meta">{libraryAssetMeta(asset)}</span>
                    </span>
                  </label>
                </li>
              {/each}
            </ul>
          {/if}
          {#if overflow}
            <p class="field-error" role="alert">A message can include at most 8 files. Remove one before attaching.</p>
          {/if}
        </div>
        <div class="dialog-footer">
          <Button variant="ghost" size="sm" onclick={onClose}>Cancel</Button>
          <Button variant="primary" size="sm" disabled={!selected.length || overflow} onclick={attach}>
            Attach {selected.length || ''}
          </Button>
        </div>
      </div>
    {/snippet}
  </Dialog.Content>
</Dialog.Root>
