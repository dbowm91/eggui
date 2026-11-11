<script lang="ts">
  import { Menu } from '@lucide/svelte';
  import { app } from '../../app-state.svelte';
  import NotificationBell from './NotificationBell.svelte';
</script>

<header class="topbar">
  <button class="btn btn--ghost btn--icon" type="button" aria-label="Open navigation" onclick={() => app.openSidebar()}>
    <Menu class="icon" aria-hidden="true" />
  </button>
  <div class="topbar-actions">
    <NotificationBell />
  </div>
</header>

<style>
  .topbar {
    justify-content: space-between;
  }

  .topbar-actions {
    display: flex;
    align-items: center;
    gap: 6px;
  }
</style>
