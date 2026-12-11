<script lang="ts">
  import { DropdownMenu } from 'bits-ui';
  import { MoreHorizontal } from '@lucide/svelte';
  import { tick } from 'svelte';

  let {
    headingKey,
    headingText,
    open,
    disabled = false,
    canMoveUp = true,
    canMoveDown = true,
    onOpenChange,
    onInsert,
    onMove,
    onDuplicate,
    onCopyLink,
    onDelete,
    onAskForChange,
    onHandleClick,
    onHandlePointerDown,
    onHandleKeydown
  }: {
    headingKey: string;
    headingText: string;
    open: boolean;
    disabled?: boolean;
    canMoveUp?: boolean;
    canMoveDown?: boolean;
    onOpenChange: (open: boolean) => void;
    onInsert: (key: string, heading: string) => void;
    onMove: (key: string, delta: number) => void;
    onDuplicate: (key: string) => void;
    onCopyLink: (key: string) => void;
    onDelete: (key: string) => void;
    /** Space M007: ask the agent for a change to this section. */
    onAskForChange?: (key: string, heading: string, trigger?: HTMLElement | null) => void;
    onHandleClick?: () => boolean;
    onHandlePointerDown?: (event: PointerEvent) => void;
    onHandleKeydown?: (event: KeyboardEvent) => void;
  } = $props();

  let triggerEl = $state<HTMLButtonElement | null>(null);
  let pointerPress: { x: number; y: number } | null = null;
  let insertInputEl = $state<HTMLInputElement | null>(null);
  let insertOpen = $state(false);
  let headingDraft = $state('');

  function menuId(key: string): string {
    return 'page-section-menu-' + Array.from(key).map(character => (character.codePointAt(0) ?? 0).toString(16)).join('-');
  }

  function menuOpenChange(next: boolean, restoreFocus = true) {
    if (next) {
      insertOpen = false;
      headingDraft = '';
    } else {
      insertOpen = false;
      headingDraft = '';
      if (restoreFocus) void tick().then(() => requestAnimationFrame(() => triggerEl?.focus()));
    }
    onOpenChange(next);
  }

  function handleTriggerClick(event: MouseEvent) {
    triggerEl = event.currentTarget as HTMLButtonElement;
    if (onHandleClick?.() === false) {
      event.preventDefault();
      event.stopPropagation();
    }
  }

  function handleTriggerKeydown(event: KeyboardEvent) {
    triggerEl = event.currentTarget as HTMLButtonElement;
    onHandleKeydown?.(event);
  }

  function handleTriggerPointerDown(event: PointerEvent) {
    triggerEl = event.currentTarget as HTMLButtonElement;
    pointerPress = { x: event.clientX, y: event.clientY };
    if (event.pointerType === 'mouse') {
      // The handle is also the drag handle. A menu that opens on the
      // pointerdown would cover the page and swallow the drag, so the menu
      // opens on the press instead, in `handleTriggerPointerUp`.
      event.preventDefault();
    }
    onHandlePointerDown?.(event);
  }

  function handleTriggerPointerUp(event: PointerEvent) {
    const press = pointerPress;
    pointerPress = null;
    if (event.pointerType !== 'mouse' || !press) return;
    const moved = Math.hypot(event.clientX - press.x, event.clientY - press.y) > 4;
    // A press that did not move is a click, and a click opens the menu. A
    // drag moves the section instead and leaves the menu closed.
    if (!moved) menuOpenChange(true, false);
  }

  function beginInsert(event: Event) {
    event.preventDefault();
    insertOpen = true;
    headingDraft = '';
    void tick().then(() => insertInputEl?.focus());
  }

  function submitInsert(event: SubmitEvent) {
    event.preventDefault();
    const heading = headingDraft.trim();
    if (!heading) {
      insertInputEl?.focus();
      return;
    }
    onInsert(headingKey, heading);
    menuOpenChange(false, false);
  }

  function handleInsertKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      menuOpenChange(false);
      return;
    }
    if (event.key === 'Enter') {
      event.preventDefault();
      submitInsert(new Event('submit', { cancelable: true }) as SubmitEvent);
      return;
    }
    event.stopPropagation();
  }

  function handleMenuKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      void tick().then(() => requestAnimationFrame(() => triggerEl?.focus()));
    }
  }
</script>

<DropdownMenu.Root open={open} onOpenChange={menuOpenChange}>
  <DropdownMenu.Trigger
    class="page-section-handle"
    type="button"
    aria-label={'Actions for section ' + headingText}
    aria-haspopup="menu"
    aria-expanded={open}
    aria-controls={menuId(headingKey)}
    data-section-handle={headingKey}
    disabled={disabled}
    onclick={handleTriggerClick}
    onpointerdown={handleTriggerPointerDown}
    onpointerup={handleTriggerPointerUp}
    onkeydown={handleTriggerKeydown}
  >
    <MoreHorizontal size={16} aria-hidden="true" />
  </DropdownMenu.Trigger>
  <DropdownMenu.Portal>
    <DropdownMenu.Content
      id={menuId(headingKey)}
      class="menu-content page-section-menu-content"
      sideOffset={4}
      align="end"
      collisionPadding={10}
      onkeydown={handleMenuKeydown}
    >
      {#if insertOpen}
        <form class="page-section-insert-form" onsubmit={submitInsert}>
          <label for={'page-section-insert-' + headingKey}>New heading</label>
          <input
            id={'page-section-insert-' + headingKey}
            class="input page-section-insert-input"
            bind:this={insertInputEl}
            bind:value={headingDraft}
            maxlength="160"
            aria-label="New heading"
            onkeydown={handleInsertKeydown}
          />
          <button class="menu-item page-section-insert-submit" type="submit" disabled={!headingDraft.trim()}>Insert below</button>
        </form>
      {:else}
        <DropdownMenu.Item class="menu-item" closeOnSelect={false} onSelect={beginInsert}>Insert below</DropdownMenu.Item>
        <DropdownMenu.Item class="menu-item" disabled={disabled || !canMoveUp} onSelect={() => onMove(headingKey, -1)}>Move up</DropdownMenu.Item>
        <DropdownMenu.Item class="menu-item" disabled={disabled || !canMoveDown} onSelect={() => onMove(headingKey, 1)}>Move down</DropdownMenu.Item>
        <DropdownMenu.Item class="menu-item" disabled={disabled} onSelect={() => onDuplicate(headingKey)}>Duplicate</DropdownMenu.Item>
        <DropdownMenu.Item class="menu-item" onSelect={() => onCopyLink(headingKey)}>Copy link</DropdownMenu.Item>
        {#if onAskForChange}
          <DropdownMenu.Item class="menu-item" disabled={disabled} onSelect={() => onAskForChange(headingKey, headingText, triggerEl)}>Ask for change</DropdownMenu.Item>
        {/if}
        <DropdownMenu.Separator class="menu-separator" />
        <DropdownMenu.Item class="menu-item menu-item--danger" disabled={disabled} onSelect={() => onDelete(headingKey)}>Delete</DropdownMenu.Item>
      {/if}
    </DropdownMenu.Content>
  </DropdownMenu.Portal>
</DropdownMenu.Root>

<style>
  :global(.page-section-handle) {
    display: inline-flex;
    flex: 0 0 auto;
    align-items: center;
    justify-content: center;
    width: 28px;
    height: 28px;
    padding: 0;
    border: 1px solid transparent;
    border-radius: .35rem;
    background: transparent;
    color: var(--text-muted, var(--muted, #888));
    cursor: grab;
    touch-action: none;
  }
  :global(.page-section-handle:hover) { background: var(--surface-raised, rgba(127,127,127,.12)); color: inherit; }
  :global(.page-section-handle:active) { cursor: grabbing; }
  :global(.page-section-handle:focus-visible) { outline: 2px solid var(--accent); outline-offset: 2px; }
  :global(.page-section-handle:disabled) { cursor: not-allowed; opacity: .55; }
  :global(.page-section-menu-content) { min-width: 180px; }
  :global(.page-section-insert-form) { display: grid; gap: 6px; padding: 5px; }
  :global(.page-section-insert-form label) { color: var(--muted); font-size: var(--fs-md); }
  :global(.page-section-insert-input) { width: 100%; box-sizing: border-box; }
  :global(.page-section-insert-submit) { justify-content: center; }
  @media (max-width: 639px) {
    :global(.page-section-handle) { width: 44px; height: 44px; }
  }
</style>
