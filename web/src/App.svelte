<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { app } from './lib/app-state.svelte';
  import { router } from './lib/router.svelte';
  import ChatWorkspace from './lib/components/chat/ChatWorkspace.svelte';
  import ConnectionsPage from './lib/components/connections/ConnectionsPage.svelte';
  import CommandPalette from './lib/components/layout/CommandPalette.svelte';
  import ProjectSettingsDialog from './lib/components/layout/ProjectSettingsDialog.svelte';
  import ProjectHome from './lib/components/project/ProjectHome.svelte';
  import SearchDialog from './lib/components/layout/SearchDialog.svelte';
  import Sidebar from './lib/components/layout/Sidebar.svelte';
  import TopBar from './lib/components/layout/TopBar.svelte';
  import SettingsPage from './lib/components/settings/SettingsPage.svelte';
  import MemoryEditor from './lib/components/settings/MemoryEditor.svelte';
  import ConfirmDialog from './lib/components/ui/ConfirmDialog.svelte';
  import ToastRegion from './lib/components/ui/ToastRegion.svelte';
  import { AlertCircle } from '@lucide/svelte';

  const projectRoute = $derived(router.route.name === 'project' ? router.route : null);
  const projectTitle = $derived(
    projectRoute ? app.folders.find(folder => folder.id === projectRoute.folderId)?.name ?? 'Project' : ''
  );
  const title = $derived(
    router.route.name === 'connections'
      ? 'Connections · EggUI'
      : router.route.name === 'settings'
        ? 'Settings · EggUI'
        : projectRoute
          ? `${projectTitle} · EggUI`
          : app.currentConversation?.title
            ? `${app.currentConversation.title} · EggUI`
            : 'EggUI'
  );

  $effect(() => {
    const route = router.route;
    if (app.booting || !app.online) return;
    untrack(() => void app.onRouteChange(route));
  });

  onMount(() => {
    void app.start();
    return () => app.dispose();
  });
</script>

<svelte:head>
  <title>{title}</title>
  <meta name="description" content="A local-first AI chat workspace." />
</svelte:head>

<a class="skip-link" href="#main-content">Skip to content</a>

<div class="app-shell">
  <Sidebar />
  <div class="app-main">
    <TopBar />
    <div class="app-content" id="main-content" tabindex="-1">
      {#if app.bootError}
        <div class="app-banner" role="alert">
          <AlertCircle class="icon" aria-hidden="true" />
          <div>
            <strong>Local server unavailable</strong>
            <p>{app.bootError}</p>
          </div>
        </div>
      {/if}
      {#if router.route.name === 'connections'}
        <ConnectionsPage />
      {:else if router.route.name === 'settings'}
        <SettingsPage />
      {:else if projectRoute}
        <ProjectHome folderId={projectRoute.folderId} />
      {:else}
        <ChatWorkspace />
      {/if}
    </div>
  </div>
</div>

<CommandPalette />
<SearchDialog />
<ProjectSettingsDialog />
<ToastRegion />
<MemoryEditor />
<ConfirmDialog />
