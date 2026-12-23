<script lang="ts">
  import type { SettingsTab, SettingsTabId } from '../../settings-tabs';

  let {
    tabs,
    active,
    onselect,
    errors = {}
  }: {
    tabs: readonly SettingsTab[];
    active: SettingsTabId;
    onselect: (tab: SettingsTabId) => void;
    errors?: Partial<Record<SettingsTabId, string>>;
  } = $props();

  function onTabKeydown(event: KeyboardEvent) {
    const current = (event.target as HTMLElement).dataset.tab as SettingsTabId | undefined;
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
    document.getElementById('settings-tab-' + target.id)?.focus();
  }
</script>

<div class="settings-tabs" role="tablist" aria-label="Settings sections" tabindex="-1" onkeydown={onTabKeydown}>
  {#each tabs as tab (tab.id)}
    <button
      id={'settings-tab-' + tab.id}
      type="button"
      role="tab"
      data-tab={tab.id}
      aria-selected={active === tab.id}
      aria-label={errors[tab.id] ? tab.label + ', has an error' : undefined}
      aria-controls="settings-panel"
      tabindex={active === tab.id ? 0 : -1}
      onclick={() => onselect(tab.id)}
    >
      {tab.label}
      {#if errors[tab.id]}
        <span class="settings-tab-error-dot" aria-hidden="true"></span>
      {/if}
    </button>
  {/each}
</div>
