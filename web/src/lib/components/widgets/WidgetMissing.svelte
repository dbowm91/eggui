<script lang="ts">
  import { onMount } from 'svelte';

  let settled = $state(false);

  onMount(() => {
    const timer = window.setTimeout(() => { settled = true; }, 16);
    return () => window.clearTimeout(timer);
  });
</script>

{#if settled}
  <span class="widget-missing">Missing component</span>
{:else}
  <span class="widget-placeholder" aria-hidden="true"></span>
{/if}
