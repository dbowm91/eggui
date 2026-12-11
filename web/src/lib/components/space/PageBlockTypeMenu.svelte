<script module lang="ts">
  /** The block types the type menu offers, the way the reference offers them. */
  export type PageBlockType =
    | 'text'
    | 'heading1'
    | 'heading2'
    | 'heading3'
    | 'bulleted'
    | 'numbered'
    | 'checklist'
    | 'quote';
</script>

<script lang="ts">
  import { DropdownMenu } from 'bits-ui';
  import { Heading1, Heading2, Heading3, List, ListChecks, ListOrdered, Pilcrow, Quote } from '@lucide/svelte';

  let {
    kind = 'text',
    disabled = false,
    label = 'Change block type',
    onChoose
  }: {
    kind?: PageBlockType;
    disabled?: boolean;
    label?: string;
    onChoose: (type: PageBlockType) => void;
  } = $props();

  let open = $state(false);

  const items: { type: PageBlockType; label: string; icon: typeof Pilcrow }[] = [
    { type: 'text', label: 'Text', icon: Pilcrow },
    { type: 'heading1', label: 'Heading 1', icon: Heading1 },
    { type: 'heading2', label: 'Heading 2', icon: Heading2 },
    { type: 'heading3', label: 'Heading 3', icon: Heading3 },
    { type: 'bulleted', label: 'Bulleted list', icon: List },
    { type: 'numbered', label: 'Numbered list', icon: ListOrdered },
    { type: 'checklist', label: 'Checklist', icon: ListChecks },
    { type: 'quote', label: 'Quote', icon: Quote }
  ];
</script>

<DropdownMenu.Root bind:open>
  <DropdownMenu.Trigger
    class="page-block-control"
    type="button"
    aria-label={label}
    aria-haspopup="menu"
    aria-expanded={open}
    disabled={disabled}
  >
    <Pilcrow size={15} aria-hidden="true" />
  </DropdownMenu.Trigger>
  <DropdownMenu.Portal>
    <DropdownMenu.Content class="menu-content page-block-type-menu" sideOffset={4} align="start" collisionPadding={10}>
      {#each items as item (item.type)}
        <DropdownMenu.Item
          class="menu-item page-block-type-item"
          aria-current={item.type === kind ? 'true' : undefined}
          onSelect={() => onChoose(item.type)}
        >
          <item.icon size={15} aria-hidden="true" />
          <span>{item.label}</span>
        </DropdownMenu.Item>
      {/each}
    </DropdownMenu.Content>
  </DropdownMenu.Portal>
</DropdownMenu.Root>

<style>
  :global(.page-block-control) {
    display: inline-flex;
    flex: 0 0 auto;
    align-items: center;
    justify-content: center;
    width: 26px;
    height: 26px;
    padding: 0;
    border: 1px solid transparent;
    border-radius: .35rem;
    background: transparent;
    color: var(--text-muted, var(--muted, #888));
    cursor: pointer;
  }
  :global(.page-block-control:hover) { background: var(--surface-raised, rgba(127,127,127,.12)); color: inherit; }
  :global(.page-block-control:focus-visible) { outline: 2px solid var(--accent); outline-offset: 2px; }
  :global(.page-block-control:disabled) { cursor: not-allowed; opacity: .55; }
  @media (max-width: 639px) {
    /* Space M015: the phone gutter holds the block controls, so they are a
       thumb-sized glyph rather than a desktop-sized one. */
    :global(.page-block-control) { width: 32px; height: 32px; }
  }
  :global(.page-block-type-menu) { min-width: 11rem; }
  :global(.page-block-type-item) { display: flex; align-items: center; gap: .5rem; }
  :global(.page-block-type-item[aria-current="true"]) { font-weight: 650; }
</style>
