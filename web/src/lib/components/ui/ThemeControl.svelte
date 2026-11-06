<script lang="ts">
  import { Monitor, Moon, Sun } from '@lucide/svelte';
  import { theme, type ThemeMode } from '../../theme.svelte';

  const modes: Array<{ value: ThemeMode; label: string; icon: typeof Sun }> = [
    { value: 'system', label: 'System', icon: Monitor },
    { value: 'light', label: 'Light', icon: Sun },
    { value: 'dark', label: 'Dark', icon: Moon }
  ];
</script>

<div class="segmented" role="group" aria-label="Appearance">
  {#each modes as mode (mode.value)}
    <button
      type="button"
      aria-pressed={theme.mode === mode.value}
      onclick={() => theme.setMode(mode.value)}
    >
      <mode.icon class="icon-sm" aria-hidden="true" />
      {mode.label}
    </button>
  {/each}
</div>
