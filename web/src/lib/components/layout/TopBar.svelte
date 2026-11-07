<script lang="ts">
  import { Menu } from '@lucide/svelte';
  import { app } from '../../app-state.svelte';
</script>

<header class="topbar">
  <button class="btn btn--ghost btn--icon" type="button" aria-label="Open navigation" onclick={() => app.openSidebar()}>
    <Menu class="icon" aria-hidden="true" />
  </button>
</header>
