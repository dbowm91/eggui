<script lang="ts">
  import { theme, themes } from '../../theme.svelte';
</script>

<div class="theme-grid" role="group" aria-label="Appearance theme">
  {#each themes as item (item.value)}
    <button
      type="button"
      class="theme-option"
      class:is-active={theme.mode === item.value}
      aria-pressed={theme.mode === item.value}
      title={item.description}
      onclick={() => theme.setMode(item.value)}
    >
      <span class="theme-swatch theme-swatch--{item.value}" aria-hidden="true">
        <span></span>
        <span></span>
      </span>
      <span class="theme-option-copy">
        <strong>{item.label}</strong>
        <small>{item.description}</small>
      </span>
    </button>
  {/each}
</div>
