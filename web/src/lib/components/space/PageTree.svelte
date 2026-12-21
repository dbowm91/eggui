<script lang="ts">
  import { DropdownMenu } from 'bits-ui';
  import { MoreHorizontal } from '@lucide/svelte';
  import { tick } from 'svelte';
  import { spaceState, type PageTreeNode } from '../../space-state.svelte';

  let {
    roots,
    selectedId,
    showArchived = false,
    label = 'Page tree',
    onSelect,
    onRestore
  }: {
    roots: PageTreeNode[];
    selectedId: string | null;
    showArchived?: boolean;
    label?: string;
    onSelect: (id: string) => void;
    onRestore?: (id: string) => void;
  } = $props();

  let treeRoot = $state<HTMLDivElement | null>(null);
  let openMenuId = $state<string | null>(null);

  function expanded(id: string): boolean {
    return spaceState.isExpanded(id);
  }

  function toggle(id: string) {
    spaceState.toggleExpanded(id);
  }

  function focusId(id: string) {
    const items = Array.from(treeRoot?.querySelectorAll<HTMLElement>('[role="treeitem"]') ?? []);
    items.find(item => item.dataset.pageId === id)?.focus();
  }

  function focusMenuTrigger(id: string) {
    const buttons = Array.from(treeRoot?.querySelectorAll<HTMLButtonElement>('[data-page-actions-id]') ?? []);
    buttons.find(button => button.dataset.pageActionsId === id)?.focus();
  }

  function menuOpenChange(id: string, open: boolean) {
    if (open) {
      openMenuId = id;
      return;
    }
    if (openMenuId !== id) return;
    openMenuId = null;
    // DropdownMenu is portalled, so restore focus to the row's trigger after
    // the closing portal has left the document. A successful move then
    // restores focus to the moved treeitem instead.
    void tick().then(() => requestAnimationFrame(() => focusMenuTrigger(id)));
  }

  async function reorder(id: string, direction: 'up' | 'down') {
    if (!(await spaceState.reorderPage(id, direction))) return;
    await tick();
    requestAnimationFrame(() => focusId(id));
  }

  function handleKeydown(event: KeyboardEvent) {
    const current = event.target instanceof HTMLElement
      ? event.target.closest<HTMLElement>('[role="treeitem"]')
      : null;
    if (!current?.dataset.pageId) return;
    const visible = Array.from(treeRoot?.querySelectorAll<HTMLElement>('[role="treeitem"]') ?? []);
    const index = visible.indexOf(current);
    let target: HTMLElement | undefined;
    if (event.key === 'ArrowDown') target = visible[Math.min(index + 1, visible.length - 1)];
    else if (event.key === 'ArrowUp') target = visible[Math.max(index - 1, 0)];
    else if (event.key === 'Home') target = visible[0];
    else if (event.key === 'End') target = visible[visible.length - 1];
    else if (event.key === 'ArrowRight') {
      const id = current.dataset.pageId;
      const node = findNode(roots, id);
      if (node?.children.length && !expanded(id)) toggle(id);
      else if (node?.children.length) target = visible.find(button => button.dataset.pageId === node.children[0].page.id);
    } else if (event.key === 'ArrowLeft') {
      const id = current.dataset.pageId;
      const node = findNode(roots, id);
      if (node?.children.length && expanded(id)) toggle(id);
      else if (node?.page.parent_id) target = visible.find(button => button.dataset.pageId === node.page.parent_id);
    } else if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      onSelect(current.dataset.pageId);
      return;
    } else return;
    event.preventDefault();
    target?.focus();
  }

  function findNode(nodes: PageTreeNode[], id: string): PageTreeNode | undefined {
    for (const node of nodes) {
      if (node.page.id === id) return node;
      const child = findNode(node.children, id);
      if (child) return child;
    }
    return undefined;
  }
</script>

{#snippet renderNodes(nodes: PageTreeNode[], level: number)}
  <ul class="space-tree-list" role={level === 0 ? 'tree' : 'group'} aria-label={level === 0 ? 'Pages' : undefined} onkeydown={level === 0 ? handleKeydown : undefined}>
    {#each nodes as node, index (node.page.id)}
      <li role="none">
        <!-- M010: the row menu sits inside the treeitem, so the tree owns
             treeitems only. A menu button beside the treeitem would be a
             child the tree does not allow. The tree container owns the
             keyboard handling: the arrow keys move between treeitems and
             Enter or Space selects one. -->
        <div
          class="space-tree-item"
          role="treeitem"
          style={'--tree-level: ' + level}
          data-page-id={node.page.id}
          aria-level={level + 1}
          aria-label={node.page.title}
          aria-expanded={node.children.length ? expanded(node.page.id) : undefined}
          aria-current={selectedId === node.page.id ? 'page' : undefined}
          aria-selected={selectedId === node.page.id}
          tabindex={selectedId === node.page.id || (!selectedId && level === 0 && index === 0) ? 0 : -1}
          onclick={event => {
            if ((event.target as HTMLElement).closest('.space-tree-actions-trigger')) return;
            onSelect(node.page.id);
          }}
          onkeydown={event => {
            if (event.key !== 'Enter' && event.key !== ' ') return;
            event.preventDefault();
            event.stopPropagation();
            onSelect(node.page.id);
          }}
        >
          {#if node.children.length}
            <span class="space-tree-chevron" aria-hidden="true">{expanded(node.page.id) ? '▾' : '▸'}</span>
          {:else}
            <span class="space-tree-chevron" aria-hidden="true"></span>
          {/if}
          <!-- The column is narrow, so a long title is cut. The full title
               stays in the tooltip and in the row's accessible name. -->
          <span class="space-tree-title" title={node.page.title}>{node.page.title}</span>
          {#if node.page.archived_at_ms !== null}
            <span class="space-tree-archived">Archived</span>
          {/if}
          <DropdownMenu.Root
            open={openMenuId === node.page.id}
            onOpenChange={open => menuOpenChange(node.page.id, open)}
          >
            <DropdownMenu.Trigger
              class="space-tree-actions-trigger"
              type="button"
              aria-label={'Actions for ' + node.page.title}
              aria-haspopup="menu"
              aria-expanded={openMenuId === node.page.id}
              data-page-actions-id={node.page.id}
            >
              <MoreHorizontal size={16} aria-hidden="true" />
            </DropdownMenu.Trigger>
            <DropdownMenu.Portal>
              <DropdownMenu.Content class="menu-content space-tree-menu-content" sideOffset={4} align="end" collisionPadding={10}>
                <DropdownMenu.Item class="menu-item" disabled={index === 0 || node.page.archived_at_ms !== null} onSelect={() => void reorder(node.page.id, 'up')}>Move up</DropdownMenu.Item>
                <DropdownMenu.Item class="menu-item" disabled={index === nodes.length - 1 || node.page.archived_at_ms !== null} onSelect={() => void reorder(node.page.id, 'down')}>Move down</DropdownMenu.Item>
                {#if showArchived && node.page.archived_at_ms !== null && onRestore}
                  <DropdownMenu.Separator class="menu-separator" />
                  <DropdownMenu.Item class="menu-item" onSelect={() => onRestore?.(node.page.id)}>Restore</DropdownMenu.Item>
                {/if}
              </DropdownMenu.Content>
            </DropdownMenu.Portal>
          </DropdownMenu.Root>
        </div>
        {#if node.children.length && expanded(node.page.id)}
          {@render renderNodes(node.children, level + 1)}
        {/if}
      </li>
    {/each}
  </ul>
{/snippet}

<div class="space-tree" bind:this={treeRoot} role="region" aria-label={label}>
  {#if roots.length}
    {@render renderNodes(roots, 0)}
  {:else}
    <p class="space-empty-hint">{showArchived ? 'No archived pages.' : 'No pages yet. Create one to get started.'}</p>
  {/if}
</div>

<style>
  .space-tree { min-height: 0; overflow: auto; }
  .space-tree-list { list-style: none; margin: 0; padding: 0; }
  .space-tree-list[role="group"] { padding-left: 1rem; }
  .space-tree-item { display: flex; flex: 1 1 auto; align-items: center; gap: .4rem; min-width: 0; width: auto; border: 0; border-radius: .4rem; padding: .3rem .45rem; padding-left: calc(.5rem + var(--tree-level) * .25rem); color: inherit; background: transparent; text-align: left; cursor: pointer; }
  .space-tree-item:hover, .space-tree-item[aria-current="page"] { background: var(--surface-hover, rgba(127,127,127,.14)); }
  .space-tree-item:focus-visible { outline: 2px solid var(--accent, #6c9fff); outline-offset: 1px; }
  :global(.space-tree-actions-trigger) { display: inline-flex; flex: 0 0 auto; align-items: center; justify-content: center; width: 26px; height: 26px; padding: 0; border: 1px solid transparent; border-radius: .35rem; color: var(--text-muted, #888); background: transparent; cursor: pointer; }
  :global(.space-tree-actions-trigger:hover) { color: inherit; background: var(--surface-hover, rgba(127,127,127,.14)); }
  :global(.space-tree-actions-trigger:focus-visible) { outline: 2px solid var(--accent, #6c9fff); outline-offset: 1px; }
  :global(.space-tree-menu-content) { min-width: 160px; }
  /* M010: the phone's page list offers the same reorder menu, and the
     trigger keeps the 44-pixel phone target. */
  @media (max-width: 640px) { :global(.space-tree-actions-trigger) { width: 44px; height: 44px; } }
  .space-tree-chevron { flex: 0 0 1rem; text-align: center; color: var(--text-muted, #888); }
  /* Space M014: a page title reads on two lines instead of losing its words
     to an ellipsis, so the list stays readable at the rail's width. */
  .space-tree-title { display: -webkit-box; flex: 1 1 auto; min-width: 0; overflow: hidden; overflow-wrap: anywhere; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; font-size: var(--fs-base); line-height: 1.3; }
  /* The row menu stays out of the list until the owner is on the row. */
  .space-tree-item :global(.space-tree-actions-trigger) { opacity: 0; transition: opacity .12s ease; }
  .space-tree-item:hover :global(.space-tree-actions-trigger),
  .space-tree-item:focus-within :global(.space-tree-actions-trigger) { opacity: 1; }
  @media (max-width: 640px) { .space-tree-item :global(.space-tree-actions-trigger) { opacity: 1; } }
  .space-tree-archived { margin-left: auto; color: var(--text-muted, #888); font-size: var(--fs-md); }
  .space-empty-hint { padding: .75rem; color: var(--text-muted, #888); }
</style>
