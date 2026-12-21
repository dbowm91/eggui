<script lang="ts">
  import { Bell } from '@lucide/svelte';
  import { scheduledState } from '../../scheduled-state.svelte';

  type Props = {
    /** `topbar` sits in the mobile top bar; `sidebar` sits in the sidebar footer. */
    placement?: 'topbar' | 'sidebar';
  };

  let { placement = 'topbar' }: Props = $props();

  const panelOpen = $derived(
    scheduledState.notificationPanelOpen && scheduledState.notificationPanelPlacement === placement
  );

  function toggle() {
    const next = !panelOpen;
    scheduledState.notificationPanelPlacement = placement;
    scheduledState.notificationPanelOpen = next;
    if (next) void scheduledState.loadNotifications();
  }
</script>

<button
  class={placement === 'sidebar' ? 'nav-row bell-nav' : 'btn btn--ghost btn--icon bell-button'}
  class:is-current={panelOpen}
  type="button"
  aria-label={scheduledState.unread > 0 ? `Notifications, ${scheduledState.unread} unread` : 'Notifications'}
  aria-expanded={panelOpen}
  onclick={toggle}
>
  <Bell class={placement === 'sidebar' ? 'icon-sm' : 'icon'} aria-hidden="true" />
  {#if placement === 'sidebar'}
    <span class="bell-nav-label">Notifications</span>
  {/if}
  {#if scheduledState.unread > 0}
    <span class={placement === 'sidebar' ? 'bell-nav-count' : 'bell-badge'} aria-hidden="true">
      {scheduledState.unread > 9 ? '9+' : scheduledState.unread}
    </span>
  {/if}
</button>

<style>
  .bell-button {
    position: relative;
  }

  .bell-nav {
    justify-content: flex-start;
  }

  .bell-nav-label {
    flex: 1;
    text-align: left;
  }

  .bell-nav-count {
    min-width: 20px;
    height: 18px;
    padding: 0 6px;
    border-radius: 999px;
    background: var(--danger, #b42318);
    color: #fff;
    font-size: var(--fs-md);
    font-weight: 700;
    line-height: 18px;
    text-align: center;
  }

  .bell-badge {
    position: absolute;
    top: 2px;
    right: 1px;
    min-width: 16px;
    height: 16px;
    padding: 0 4px;
    border-radius: 999px;
    background: var(--danger, #b42318);
    color: #fff;
    font-size: var(--fs-md);
    font-weight: 700;
    line-height: 16px;
    text-align: center;
  }
</style>
