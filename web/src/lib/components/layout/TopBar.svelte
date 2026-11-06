<script lang="ts">
  import { Menu, Search, Settings } from '@lucide/svelte';
  import { app } from '../../app-state.svelte';
  import { router } from '../../router.svelte';
</script>

<header class="topbar">
  <button class="btn btn--ghost btn--icon mobile-only" type="button" aria-label="Open navigation" onclick={() => app.openSidebar()}>
    <Menu class="icon" aria-hidden="true" />
  </button>
  <a href="#/chat" class="topbar-brand mobile-only">
    <span class="brand-mark">e</span>
    <span>EGGUI</span>
  </a>
  <div class="topbar-section">
    <span class="eyebrow">
      {router.route.name === 'connections' ? 'Providers' : router.route.name === 'settings' ? 'Workspace' : app.selectedConversationId ? 'Conversation' : 'Workspace'}
    </span>
  </div>
  <div class="topbar-spacer"></div>
  <button class="btn btn--secondary btn--sm command-trigger" type="button" onclick={() => app.openCommand()}>
    <Search class="icon-sm" aria-hidden="true" />
    <span class="command-trigger-label">Search</span>
    <kbd class="kbd">⌘K</kbd>
  </button>
  <a class="btn btn--ghost btn--icon" href="#/settings" aria-label="Open settings">
    <Settings class="icon" aria-hidden="true" />
  </a>
  <span class="topbar-status">
    <span class="status-dot" class:ready={app.online}></span>
    <span>{app.online ? 'Local' : app.booting ? 'Connecting' : 'Offline'}</span>
  </span>
</header>
