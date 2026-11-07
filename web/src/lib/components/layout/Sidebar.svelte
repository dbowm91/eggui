<script lang="ts">
  import { Dialog } from 'bits-ui';
  import { X } from '@lucide/svelte';
  import { app } from '../../app-state.svelte';
  import SidebarContent from './SidebarContent.svelte';
  import { withoutStyle } from '../ui/props';
</script>

<aside class="app-sidebar" aria-label="Workspace navigation">
  <SidebarContent />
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
        <SidebarContent />
      </div>
    {/snippet}
  </Dialog.Content>
</Dialog.Root>
