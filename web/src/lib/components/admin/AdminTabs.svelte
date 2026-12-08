<script lang="ts">
  import type { AdminTab, AdminTabId } from '../../admin-tabs';

  let { tabs, active, onselect }: {
    tabs: readonly AdminTab[];
    active: AdminTabId;
    onselect: (tab: AdminTabId) => void;
  } = $props();

  $effect(() => {
    const selected = document.getElementById('admin-tab-' + active);
    selected?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
  });

  function onTabKeydown(event: KeyboardEvent) {
    const current = (event.target as HTMLElement).dataset.tab as AdminTabId | undefined;
    const index = tabs.findIndex(tab => tab.id === current);
    if (index < 0) return;

    let next = index;
    if (event.key === 'ArrowRight') next = (index + 1) % tabs.length;
    else if (event.key === 'ArrowLeft') next = (index + tabs.length - 1) % tabs.length;
    else if (event.key === 'Home') next = 0;
    else if (event.key === 'End') next = tabs.length - 1;
    else return;

    event.preventDefault();
    const target = tabs[next];
    onselect(target.id);
    document.getElementById('admin-tab-' + target.id)?.focus();
  }
</script>

<div class="settings-tabs admin-tabs" role="tablist" aria-label="Administration sections" tabindex="-1" onkeydown={onTabKeydown}>
  {#each tabs as tab (tab.id)}
    <button
      id={'admin-tab-' + tab.id}
      type="button"
      role="tab"
      data-tab={tab.id}
      aria-selected={active === tab.id}
      aria-controls="admin-panel"
      tabindex={active === tab.id ? 0 : -1}
      onclick={() => onselect(tab.id)}
    >
      {tab.label}
    </button>
  {/each}
</div>
