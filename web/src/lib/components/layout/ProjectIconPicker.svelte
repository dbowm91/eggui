<script lang="ts">
  import { RotateCcw } from '@lucide/svelte';
  import {
    defaultProjectColor,
    defaultProjectIcon,
    projectColorKey,
    projectColors,
    projectIconFor,
    projectIcons
  } from '../../project-catalog';
  import ProjectIcon from './ProjectIcon.svelte';

  let {
    icon,
    color,
    onchange
  }: {
    icon: string;
    color: string;
    onchange: (icon: string, color: string) => void;
  } = $props();

  const selectedIcon = $derived(projectIconFor(icon).key);
  const selectedColor = $derived(projectColorKey(color));
</script>

<div class="project-icon-picker">
  <div class="field">
    <span id="project-icon-label">Icon</span>
    <div class="project-icon-grid" role="group" aria-labelledby="project-icon-label">
      {#each projectIcons as definition (definition.key)}
        <button
          type="button"
          class="project-icon-option"
          data-color={selectedColor}
          aria-label={definition.label}
          aria-pressed={selectedIcon === definition.key}
          title={definition.label}
          onclick={() => onchange(definition.key, selectedColor)}
        >
          <ProjectIcon icon={definition.key} color={selectedColor} size={18} />
        </button>
      {/each}
    </div>
  </div>
  <div class="field">
    <span id="project-color-label">Color</span>
    <div class="project-color-row" role="group" aria-labelledby="project-color-label">
      {#each projectColors as definition (definition.key)}
        <button
          type="button"
          class="project-color-option"
          data-color={definition.key}
          aria-label={definition.label}
          aria-pressed={selectedColor === definition.key}
          title={definition.label}
          onclick={() => onchange(selectedIcon, definition.key)}
        >
          <span class="project-color-dot" aria-hidden="true"></span>
        </button>
      {/each}
    </div>
  </div>
  <div>
    <button
      type="button"
      class="btn btn--ghost btn--sm"
      onclick={() => onchange(defaultProjectIcon, defaultProjectColor)}
    >
      <RotateCcw class="icon-sm" aria-hidden="true" /> Reset icon
    </button>
  </div>
</div>
