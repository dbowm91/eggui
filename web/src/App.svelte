<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { app } from './lib/app-state.svelte';
  import { router } from './lib/router.svelte';
  import ChatWorkspace from './lib/components/chat/ChatWorkspace.svelte';
  import ConnectionsPage from './lib/components/connections/ConnectionsPage.svelte';
  import LibraryPage from './lib/components/library/LibraryPage.svelte';
  import CommandPalette from './lib/components/layout/CommandPalette.svelte';
  import ProjectSettingsDialog from './lib/components/layout/ProjectSettingsDialog.svelte';
  import WorkspaceManagerDialog from './lib/components/workspaces/WorkspaceManagerDialog.svelte';
  import ProjectHome from './lib/components/project/ProjectHome.svelte';
  import SearchDialog from './lib/components/layout/SearchDialog.svelte';
  import Sidebar from './lib/components/layout/Sidebar.svelte';
  import TopBar from './lib/components/layout/TopBar.svelte';
  import ScheduledTasksPage from './lib/components/scheduled/ScheduledTasksPage.svelte';
  import TaskBanner from './lib/components/scheduled/TaskBanner.svelte';
  import NotificationPanel from './lib/components/layout/NotificationPanel.svelte';
  import { scheduledState } from './lib/scheduled-state.svelte';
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
        : router.route.name === 'library'
          ? 'Library · EggUI'
          : router.route.name === 'scheduled'
          ? 'Scheduled · EggUI'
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

<div class="app-shell" aria-busy={app.booting ? 'true' : 'false'}>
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
      {:else if router.route.name === 'library'}
        <LibraryPage />
      {:else if router.route.name === 'settings'}
        <SettingsPage />
      {:else if router.route.name === 'scheduled'}
        <ScheduledTasksPage />
      {:else if projectRoute}
        <ProjectHome folderId={projectRoute.folderId} />
      {:else}
        {#if router.route.name === 'chat' && scheduledState.conversationTask}
          <TaskBanner task={scheduledState.conversationTask} />
        {/if}
        <ChatWorkspace />
      {/if}
    </div>
  </div>
</div>

<NotificationPanel />
<CommandPalette />
<SearchDialog />
<ProjectSettingsDialog />
<WorkspaceManagerDialog />
<ToastRegion />
<MemoryEditor />
<ConfirmDialog />
