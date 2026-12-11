<script lang="ts">
  import { tick } from 'svelte';
  import type { LibraryAsset } from '../../api';
  import type { PageSummary } from '../../space-api';
  import type { PageTreeNode } from '../../space-state.svelte';
  import {
    PAGE_INSERT_ITEMS,
    pageAssetReference,
    pageImageMarkdown,
    pageInsertMarkdown,
    pageLinkMarkdown,
    type PageAssetReference,
    type PageInsertChoice,
    type PageInsertItem,
    type PageTextSelection
  } from './page-insert-content';

  type PageInsertAnchor = HTMLElement | DOMRect | null;
  type FlatPage = { page: PageSummary; level: number };

  let {
    open,
    anchor,
    assets,
    pageTree,
    textarea = null,
    insertionSelection,
    restoreFocus = true,
    onOpenChange,
    onChoose,
    onCreateImageReference
  }: {
    open: boolean;
    anchor: PageInsertAnchor;
    assets: LibraryAsset[];
    pageTree: PageTreeNode[];
    textarea?: HTMLTextAreaElement | null;
    insertionSelection?: PageTextSelection;
    /** Give the focus back to the editor when the menu closes. */
    restoreFocus?: boolean;
    onOpenChange: (open: boolean) => void;
    onChoose: (choice: PageInsertChoice) => void | number | Promise<void | number>;
    onCreateImageReference: (reference: PageAssetReference) => boolean | Promise<boolean>;
  } = $props();

  let menuEl = $state<HTMLDivElement | null>(null);
  let dismissed = $state(false);
  let view = $state<'items' | 'images' | 'pages'>('items');
  let activeIndex = $state(0);
  let imageError = $state('');
  let selection = $state<PageTextSelection>({ start: 0, end: 0 });
  let restoreCaret = 0;
  let wasVisible = false;
  let position = $state({ left: 8, top: 8 });

  const visible = $derived(open && !dismissed);
  const imageAssets = $derived(assets.filter(asset => asset.media_type.toLowerCase().startsWith('image/')));
  const flatPages = $derived(flattenPages(pageTree));

  function flattenPages(nodes: PageTreeNode[], level = 0): FlatPage[] {
    return nodes.flatMap(node => [
      { page: node.page, level },
      ...flattenPages(node.children, level + 1)
    ]);
  }

  function readSelection(): PageTextSelection {
    if (insertionSelection) return { ...insertionSelection };
    return textarea
      ? { start: textarea.selectionStart, end: textarea.selectionEnd }
      : { start: 0, end: 0 };
  }

  function anchorRect(value: PageInsertAnchor): Pick<DOMRect, 'left' | 'bottom'> {
    if (value && 'getBoundingClientRect' in value) return value.getBoundingClientRect();
    return value ?? { left: 8, bottom: 8 } as DOMRect;
  }

  function updatePosition() {
    const rect = anchorRect(anchor);
    const width = Math.min(320, Math.max(220, window.innerWidth - 16));
    const height = Math.min(420, Math.max(120, window.innerHeight - 16));
    position = {
      left: Math.max(8, Math.min(rect.left, window.innerWidth - width - 8)),
      top: Math.max(8, Math.min(rect.bottom + 4, window.innerHeight - height - 8))
    };
  }

  function focusOption(index: number) {
    const options = Array.from(menuEl?.querySelectorAll<HTMLButtonElement>('[data-insert-option]') ?? []);
    if (!options.length) return;
    const normalized = (index + options.length) % options.length;
    activeIndex = normalized;
    options[normalized]?.focus();
  }

  function restoreTextareaFocus() {
    const target = textarea;
    const caret = Math.max(0, Math.min(target?.value.length ?? restoreCaret, restoreCaret));
    void tick().then(() => {
      if (!target) return;
      target.focus();
      target.setSelectionRange(caret, caret);
    });
  }

  function dismiss(caret = selection.start) {
    restoreCaret = caret;
    dismissed = true;
    onOpenChange(false);
    restoreTextareaFocus();
  }

  function selectionForChoice(): PageTextSelection {
    return { ...selection };
  }

  async function commitChoice(choice: PageInsertChoice, fallbackCaret: number) {
    try {
      const result = await onChoose(choice);
      dismiss(typeof result === 'number' && Number.isFinite(result) ? result : fallbackCaret);
    } catch {
      imageError = 'The insert could not be applied. The page draft was not changed by this menu.';
    }
  }

  async function chooseTextItem(item: PageInsertItem) {
    const markdown = pageInsertMarkdown(item.id);
    if (markdown === null) return;
    const choice: PageInsertChoice = { id: item.id as Exclude<PageInsertChoice['id'], 'image-from-library' | 'link-to-page'>, markdown, selection: selectionForChoice() };
    await commitChoice(choice, selection.start + markdown.length);
  }

  async function chooseImage(asset: LibraryAsset) {
    imageError = '';
    const reference = pageAssetReference(asset);
    try {
      const referenced = await onCreateImageReference(reference);
      if (!referenced) {
        imageError = 'The Library reference could not be added. No image Markdown was inserted.';
        return;
      }
      const markdown = pageImageMarkdown(asset);
      await commitChoice({
        id: 'image-from-library',
        asset,
        reference,
        markdown,
        selection: selectionForChoice()
      }, selection.start + markdown.length);
    } catch {
      imageError = 'The Library reference could not be added. No image Markdown was inserted.';
    }
  }

  async function choosePage(page: PageSummary) {
    const markdown = pageLinkMarkdown(page.title, page.id);
    await commitChoice({
      id: 'link-to-page',
      page,
      markdown,
      selection: selectionForChoice()
    }, selection.start + markdown.length);
  }

  function activateItem(item: PageInsertItem) {
    imageError = '';
    if (item.kind === 'image-picker') {
      view = 'images';
      activeIndex = 0;
      void tick().then(() => focusOption(0));
    } else if (item.kind === 'page-picker') {
      view = 'pages';
      activeIndex = 0;
      void tick().then(() => focusOption(0));
    } else {
      void chooseTextItem(item);
    }
  }

  function goBack() {
    view = 'items';
    imageError = '';
    activeIndex = 0;
    void tick().then(() => focusOption(0));
  }

  function handleMenuKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      dismiss(selection.start);
      return;
    }
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp' || event.key === 'Home' || event.key === 'End') {
      const options = Array.from(menuEl?.querySelectorAll<HTMLButtonElement>('[data-insert-option]') ?? []);
      if (!options.length) return;
      event.preventDefault();
      const current = options.indexOf(document.activeElement as HTMLButtonElement);
      if (event.key === 'Home') focusOption(0);
      else if (event.key === 'End') focusOption(options.length - 1);
      else {
        const base = current < 0 ? activeIndex : current;
        focusOption(base + (event.key === 'ArrowDown' ? 1 : -1));
      }
      return;
    }
    if (event.key === 'Enter') {
      const current = menuEl?.querySelector<HTMLButtonElement>('[data-insert-option]:focus')
        ?? menuEl?.querySelectorAll<HTMLButtonElement>('[data-insert-option]')[activeIndex];
      if (current) {
        event.preventDefault();
        current.click();
      }
    }
  }

  function handleOutsidePointer(event: PointerEvent) {
    const target = event.target;
    if (!(target instanceof Node)) return;
    if (menuEl?.contains(target)) return;
    if (anchor && 'contains' in anchor && anchor.contains(target)) return;
    dismiss(selection.start);
  }

  function portal(node: HTMLElement) {
    if (typeof document !== 'undefined') document.body.appendChild(node);
    return { destroy: () => node.remove() };
  }

  $effect(() => {
    // A dismissed menu reopens when the owner opens it again. The flag is
    // cleared when the menu closes, so the next open starts from the item
    // list instead of staying dismissed for the life of the page.
    if (!open) {
      dismissed = false;
      if (wasVisible) restoreTextareaFocus();
      wasVisible = false;
      return;
    }
    dismissed = false;

    if (!wasVisible) {
      wasVisible = true;
      view = 'items';
      activeIndex = 0;
      imageError = '';
      selection = readSelection();
      restoreCaret = selection.start;
    }

    updatePosition();
    const resize = () => updatePosition();
    window.addEventListener('resize', resize);
    document.addEventListener('pointerdown', handleOutsidePointer, true);
    void tick().then(() => {
      if (visible) focusOption(activeIndex);
    });
    return () => {
      window.removeEventListener('resize', resize);
      document.removeEventListener('pointerdown', handleOutsidePointer, true);
    };
  });
</script>

{#if visible}
  <div
    bind:this={menuEl}
    use:portal
    class="page-insert-menu"
    role="menu"
    aria-label="Insert page content"
    tabindex="-1"
    style={'left: ' + position.left + 'px; top: ' + position.top + 'px'}
    onkeydown={handleMenuKeydown}
  >
    {#if view === 'items'}
      <p class="page-insert-menu-heading" role="presentation">Insert page content</p>
      {#each PAGE_INSERT_ITEMS as item, index (item.id)}
        <button
          type="button"
          role="menuitem"
          data-insert-option
          class="page-insert-menu-item"
          onfocus={() => activeIndex = index}
          onclick={() => activateItem(item)}
        >{item.label}</button>
      {/each}
    {:else if view === 'images'}
      <p class="page-insert-menu-heading" role="presentation">Choose a Library image</p>
      <button type="button" role="menuitem" data-insert-option class="page-insert-menu-item page-insert-menu-back" onfocus={() => activeIndex = 0} onclick={goBack}>Back to insert options</button>
      {#if imageAssets.length}
        {#each imageAssets as asset, index (asset.id)}
          <button
            type="button"
            role="menuitem"
            data-insert-option
            class="page-insert-menu-item"
            onfocus={() => activeIndex = index + 1}
            onclick={() => chooseImage(asset)}
          >{asset.name}</button>
        {/each}
      {:else}
        <p class="page-insert-menu-empty">No Library images are available.</p>
      {/if}
    {:else}
      <p class="page-insert-menu-heading" role="presentation">Choose a page</p>
      <button type="button" role="menuitem" data-insert-option class="page-insert-menu-item page-insert-menu-back" onfocus={() => activeIndex = 0} onclick={goBack}>Back to insert options</button>
      {#if flatPages.length}
        {#each flatPages as entry, index (entry.page.id)}
          <button
            type="button"
            role="menuitem"
            data-insert-option
            class="page-insert-menu-item"
            style={'padding-left: ' + (12 + entry.level * 14) + 'px'}
            onfocus={() => activeIndex = index + 1}
            onclick={() => choosePage(entry.page)}
          >{entry.page.title}</button>
        {/each}
      {:else}
        <p class="page-insert-menu-empty">No pages are available.</p>
      {/if}
    {/if}
    {#if imageError}
      <p class="page-insert-menu-error" role="alert">{imageError}</p>
    {/if}
  </div>
{/if}

<style>
  .page-insert-menu {
    position: fixed;
    z-index: 1000;
    display: flex;
    flex-direction: column;
    width: min(20rem, calc(100vw - 1rem));
    max-height: min(26rem, calc(100vh - 1rem));
    overflow: auto;
    padding: .35rem;
    border: 1px solid var(--border, rgba(127,127,127,.24));
    border-radius: .55rem;
    background: var(--surface, #fff);
    color: var(--text, #222);
    box-shadow: 0 10px 28px rgba(0, 0, 0, .2);
  }
  .page-insert-menu-heading { margin: .25rem .5rem .4rem; color: var(--text-muted, #777); font-size: var(--fs-md); font-weight: 600; }
  .page-insert-menu-item { display: flex; align-items: center; min-height: 2.25rem; width: 100%; border: 0; border-radius: .35rem; padding: .4rem .55rem; background: transparent; color: inherit; font: inherit; text-align: left; cursor: pointer; }
  .page-insert-menu-item:hover, .page-insert-menu-item:focus-visible { outline: none; background: var(--surface-hover, rgba(127,127,127,.14)); }
  .page-insert-menu-back { color: var(--text-muted, #777); }
  .page-insert-menu-empty, .page-insert-menu-error { margin: .35rem .5rem; font-size: var(--fs-base); }
  .page-insert-menu-error { color: var(--danger, #b33); }
  @media (max-width: 639px) {
    .page-insert-menu-item { min-height: 2.75rem; }
  }
</style>
