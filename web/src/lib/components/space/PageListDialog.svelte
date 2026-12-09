<script lang="ts">
  import { Dialog } from 'bits-ui';
  import { X } from '@lucide/svelte';
  import type { PageTreeNode } from '../../space-state.svelte';
  import PageTree from './PageTree.svelte';
  import { withoutStyle } from '../ui/props';

  // M027: on a phone the page tree is a full-screen sheet. The inline tree
  // is a strip too short to reach most pages, so the phone opens a list that
  // holds every page and keeps the tree's own keyboard handling.
  let {
    open,
    roots,
    selectedId,
    showArchived = false,
    onClose,
    onSelect,
    onRestore
  }: {
    open: boolean;
    roots: PageTreeNode[];
    selectedId: string | null;
    showArchived?: boolean;
    onClose: () => void;
    onSelect: (id: string) => void;
    onRestore?: (id: string) => void;
  } = $props();

  const titleId = 'space-pages-sheet-title';
</script>

<Dialog.Root {open} onOpenChange={value => { if (!value) onClose(); }}>
  <Dialog.Overlay>
    {#snippet child({ props })}
      {@const overlayProps = withoutStyle(props)}
      <div {...overlayProps} class="dialog-overlay"></div>
    {/snippet}
  </Dialog.Overlay>
  <Dialog.Content preventScroll={false}>
    {#snippet child({ props })}
      {@const contentProps = withoutStyle(props)}
      <div {...contentProps} class="dialog-content space-pages-sheet" aria-labelledby={titleId}>
        <div class="dialog-header">
          <Dialog.Title class="dialog-title" id={titleId}>Pages</Dialog.Title>
          <button class="btn btn--ghost btn--icon btn--sm" type="button" aria-label="Close the page list" onclick={onClose}>
            <X class="icon-sm" aria-hidden="true" />
          </button>
        </div>
        <div class="dialog-body space-pages-sheet-body">
          <PageTree
            {roots}
            {selectedId}
            {showArchived}
            label="All pages"
            {onSelect}
            {onRestore}
          />
        </div>
      </div>
    {/snippet}
  </Dialog.Content>
</Dialog.Root>

<style>
  .space-pages-sheet { width: min(520px, calc(100vw - 24px)); max-height: min(84vh, 760px); }
  .space-pages-sheet-body { min-height: 0; overflow: auto; padding: .5rem .6rem 1rem; }
  /* The sheet is the whole phone screen, so every page is one scroll away. */
  @media (max-width: 640px) {
    .space-pages-sheet {
      top: 0;
      left: 0;
      transform: none;
      width: 100vw;
      max-width: 100vw;
      height: 100dvh;
      max-height: 100dvh;
      border-radius: 0;
      animation: none;
    }
  }
</style>
