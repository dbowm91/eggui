<script lang="ts">
  import { Dialog } from 'bits-ui';
  import { X } from '@lucide/svelte';
  import { onDestroy } from 'svelte';
  import { app } from '../../app-state.svelte';
  import {
    SIDEBAR_DEFAULT_WIDTH,
    SIDEBAR_MAX_WIDTH,
    SIDEBAR_MIN_WIDTH,
    SIDEBAR_WIDTH_STEP,
    SIDEBAR_WIDTH_STEP_LARGE
  } from '../../sidebar-preferences';
  import SidebarContent from './SidebarContent.svelte';
  import { withoutStyle } from '../ui/props';

  const width = $derived(app.sidebarWidth);
  const percent = $derived(
    Math.round(((width - SIDEBAR_MIN_WIDTH) / (SIDEBAR_MAX_WIDTH - SIDEBAR_MIN_WIDTH)) * 100)
  );

  let dragging = $state(false);
  let handleEl = $state<HTMLElement | null>(null);
  let startX = 0;
  let startWidth = SIDEBAR_DEFAULT_WIDTH;
  let lastClientX = 0;
  let pointerId: number | null = null;
  let pendingFrame: number | null = null;

  function beginDrag(event: PointerEvent) {
    if (event.pointerType === 'mouse' && event.button !== 0) return;
    event.preventDefault();
    dragging = true;
    startX = event.clientX;
    startWidth = app.sidebarWidth;
    lastClientX = event.clientX;
    pointerId = event.pointerId;
    try {
      handleEl?.setPointerCapture(event.pointerId);
    } catch {
      pointerId = null;
    }
    document.body.classList.add('sidebar-resizing');
    window.addEventListener('pointermove', onPointerMove);
    window.addEventListener('pointerup', endDrag);
    window.addEventListener('pointercancel', endDrag);
    window.addEventListener('lostpointercapture', endDrag);
    window.addEventListener('blur', endDrag);
  }

  function onPointerMove(event: PointerEvent) {
    lastClientX = event.clientX;
    if (pendingFrame !== null) return;
    pendingFrame = requestAnimationFrame(() => {
      pendingFrame = null;
      app.setSidebarWidth(startWidth + (lastClientX - startX));
    });
  }

  function endDrag() {
    if (!dragging) return;
    dragging = false;
    if (pendingFrame !== null) {
      cancelAnimationFrame(pendingFrame);
      pendingFrame = null;
    }
    document.body.classList.remove('sidebar-resizing');
    window.removeEventListener('pointermove', onPointerMove);
    window.removeEventListener('pointerup', endDrag);
    window.removeEventListener('pointercancel', endDrag);
    window.removeEventListener('lostpointercapture', endDrag);
    window.removeEventListener('blur', endDrag);
    if (handleEl && pointerId !== null) {
      try {
        handleEl.releasePointerCapture(pointerId);
      } catch {
        /* Capture may already be gone. */
      }
    }
    pointerId = null;
    // Apply the final pointer position: a release inside the same animation
    // frame would otherwise drop the last move.
    app.setSidebarWidth(startWidth + (lastClientX - startX));
    // Persist once at the end of the gesture, never on every pointer move.
    app.setSidebarWidth(app.sidebarWidth, true);
  }

  function onKeydown(event: KeyboardEvent) {
    const step = event.shiftKey ? SIDEBAR_WIDTH_STEP_LARGE : SIDEBAR_WIDTH_STEP;
    let next: number | null = null;
    if (event.key === 'ArrowLeft') next = app.sidebarWidth - step;
    else if (event.key === 'ArrowRight') next = app.sidebarWidth + step;
    else if (event.key === 'Home') next = SIDEBAR_MIN_WIDTH;
    else if (event.key === 'End') next = SIDEBAR_MAX_WIDTH;
    if (next === null) return;
    event.preventDefault();
    app.setSidebarWidth(next, true);
  }

  function resetWidth() {
    app.setSidebarWidth(SIDEBAR_DEFAULT_WIDTH, true);
  }

  onDestroy(() => {
    if (pendingFrame !== null) cancelAnimationFrame(pendingFrame);
    window.removeEventListener('pointermove', onPointerMove);
    window.removeEventListener('pointerup', endDrag);
    window.removeEventListener('pointercancel', endDrag);
    window.removeEventListener('lostpointercapture', endDrag);
    window.removeEventListener('blur', endDrag);
    document.body.classList.remove('sidebar-resizing');
  });
</script>

<aside class="app-sidebar" class:is-resizing={dragging} aria-label="Workspace navigation">
  <SidebarContent scope="sidebar" />
  <!-- A focusable separator is the standard window-splitter pattern: pointer,
       keyboard, and double-click all change the sidebar width. -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div
    class="sidebar-resize-handle"
    role="separator"
    aria-orientation="vertical"
    aria-label="Resize sidebar"
    aria-valuemin={SIDEBAR_MIN_WIDTH}
    aria-valuemax={SIDEBAR_MAX_WIDTH}
    aria-valuenow={width}
    aria-valuetext="{width} pixels"
    tabindex="0"
    bind:this={handleEl}
    onpointerdown={beginDrag}
    onkeydown={onKeydown}
    ondblclick={resetWidth}
  >
    <span class="sidebar-resize-line" aria-hidden="true"></span>
    <span class="sr-only">{percent}% of the available range</span>
  </div>
</aside>

<Dialog.Root bind:open={app.sidebarOpen} onOpenChange={(open) => { if (!open) app.closeSidebar(); }}>
  <Dialog.Overlay>
    {#snippet child({ props })}
      {@const overlayProps = withoutStyle(props)}
      <div {...overlayProps} class="drawer-overlay"></div>
    {/snippet}
  </Dialog.Overlay>
  <Dialog.Content preventScroll={false} preventOverflowTextSelection={false}>
    {#snippet child({ props })}
      {@const contentProps = withoutStyle(props)}
      <div {...contentProps} class="drawer-content">
        <Dialog.Title class="sr-only">Workspace navigation</Dialog.Title>
        <Dialog.Description class="sr-only">Conversations, projects, connections, and settings.</Dialog.Description>
        <button class="drawer-close btn btn--ghost btn--icon" type="button" aria-label="Close navigation" onclick={() => app.closeSidebar()}>
          <X class="icon" aria-hidden="true" />
        </button>
        <SidebarContent scope="drawer" />
      </div>
    {/snippet}
  </Dialog.Content>
</Dialog.Root>
