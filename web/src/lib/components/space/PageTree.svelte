<script lang="ts">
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

  function expanded(id: string): boolean {
    return spaceState.isExpanded(id);
  }

  function toggle(id: string) {
    spaceState.toggleExpanded(id);
  }

  function focusId(id: string) {
    const buttons = Array.from(treeRoot?.querySelectorAll<HTMLButtonElement>('button[role="treeitem"]') ?? []);
    buttons.find(button => button.dataset.pageId === id)?.focus();
  }

  function handleKeydown(event: KeyboardEvent) {
    const current = event.target instanceof HTMLButtonElement ? event.target : null;
    if (!current?.dataset.pageId) return;
    const visible = Array.from(treeRoot?.querySelectorAll<HTMLButtonElement>('button[role="treeitem"]') ?? []);
    const index = visible.indexOf(current);
    let target: HTMLButtonElement | undefined;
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
        <div class="space-tree-row" style={'--tree-level: ' + level}>
          <button
            class="space-tree-item"
            type="button"
            role="treeitem"
            data-page-id={node.page.id}
            aria-level={level + 1}
            aria-expanded={node.children.length ? expanded(node.page.id) : undefined}
            aria-current={selectedId === node.page.id ? 'page' : undefined}
            aria-selected={selectedId === node.page.id}
            tabindex={selectedId === node.page.id || (!selectedId && level === 0 && index === 0) ? 0 : -1}
            onclick={() => onSelect(node.page.id)}
          >
            {#if node.children.length}
              <span class="space-tree-chevron" aria-hidden="true">{expanded(node.page.id) ? '▾' : '▸'}</span>
            {:else}
              <span class="space-tree-chevron" aria-hidden="true"></span>
            {/if}
            <span class="space-tree-title">{node.page.title}</span>
            {#if node.page.archived_at_ms !== null}
              <span class="space-tree-archived">Archived</span>
            {/if}
          </button>
          {#if showArchived && node.page.archived_at_ms !== null && onRestore}
            <button class="space-tree-restore" type="button" aria-label={'Restore ' + node.page.title} onclick={() => onRestore?.(node.page.id)}>Restore</button>
          {/if}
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
  .space-tree-row { display: flex; align-items: center; gap: .25rem; padding-left: calc(var(--tree-level) * .25rem); }
  .space-tree-item { display: flex; align-items: center; gap: .45rem; min-width: 0; width: 100%; border: 0; border-radius: .4rem; padding: .42rem .5rem; color: inherit; background: transparent; text-align: left; cursor: pointer; }
  .space-tree-item:hover, .space-tree-item[aria-current="page"] { background: var(--surface-hover, rgba(127,127,127,.14)); }
  .space-tree-item:focus-visible, .space-tree-restore:focus-visible { outline: 2px solid var(--accent, #6c9fff); outline-offset: 1px; }
  .space-tree-chevron { flex: 0 0 1rem; text-align: center; color: var(--text-muted, #888); }
  .space-tree-title { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .space-tree-archived { margin-left: auto; color: var(--text-muted, #888); font-size: .72rem; }
  .space-tree-restore { border: 0; border-radius: .35rem; padding: .28rem .4rem; color: inherit; background: transparent; cursor: pointer; }
  .space-empty-hint { padding: .75rem; color: var(--text-muted, #888); }
</style>
