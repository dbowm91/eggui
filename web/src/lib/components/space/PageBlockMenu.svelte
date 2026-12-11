<script lang="ts">
  import { DropdownMenu } from 'bits-ui';
  import { MoreHorizontal } from '@lucide/svelte';

  let {
    disabled = false,
    label = 'Block actions',
    onInsertBelow,
    onDuplicate,
    onDelete
  }: {
    disabled?: boolean;
    label?: string;
    onInsertBelow: () => void;
    onDuplicate: () => void;
    onDelete: () => void;
  } = $props();

  let open = $state(false);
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
    <MoreHorizontal size={15} aria-hidden="true" />
  </DropdownMenu.Trigger>
  <DropdownMenu.Portal>
    <DropdownMenu.Content class="menu-content page-block-menu" sideOffset={4} align="start" collisionPadding={10}>
      <DropdownMenu.Item class="menu-item" disabled={disabled} onSelect={() => onInsertBelow()}>Insert below</DropdownMenu.Item>
      <DropdownMenu.Item class="menu-item" disabled={disabled} onSelect={() => onDuplicate()}>Duplicate</DropdownMenu.Item>
      <DropdownMenu.Separator class="menu-separator" />
      <DropdownMenu.Item class="menu-item menu-item--danger" disabled={disabled} onSelect={() => onDelete()}>Delete</DropdownMenu.Item>
    </DropdownMenu.Content>
  </DropdownMenu.Portal>
</DropdownMenu.Root>

<style>
  :global(.page-block-menu) { min-width: 9rem; }
</style>
