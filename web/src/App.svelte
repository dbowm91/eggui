<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { app } from './lib/app-state.svelte';
  import { router } from './lib/router.svelte';
  import ChatWorkspace from './lib/components/chat/ChatWorkspace.svelte';
  import AgentsPage from './lib/components/agents/AgentsPage.svelte';
  import GroupBoard from './lib/components/agents/GroupBoard.svelte';
  import OwnerQueue from './lib/components/agents/OwnerQueue.svelte';
  import WorkItemsPage from './lib/components/tasks/WorkItemsPage.svelte';
  import ConnectionsPage from './lib/components/connections/ConnectionsPage.svelte';
  import SpacePage from './lib/components/space/SpacePage.svelte';
  import CommandPalette from './lib/components/layout/CommandPalette.svelte';
  import ProjectSettingsDialog from './lib/components/layout/ProjectSettingsDialog.svelte';
  import WorkspaceManagerDialog from './lib/components/workspaces/WorkspaceManagerDialog.svelte';
  import ProjectHome from './lib/components/project/ProjectHome.svelte';
  import SearchDialog from './lib/components/layout/SearchDialog.svelte';
  import Sidebar from './lib/components/layout/Sidebar.svelte';
  import TopBar from './lib/components/layout/TopBar.svelte';
  import ScheduledTasksPage from './lib/components/scheduled/ScheduledTasksPage.svelte';
  import NotificationPanel from './lib/components/layout/NotificationPanel.svelte';
  import PetLayer from './lib/components/pets/PetLayer.svelte';
  import SettingsPage from './lib/components/settings/SettingsPage.svelte';
  import MemoryEditor from './lib/components/settings/MemoryEditor.svelte';
  import ConfirmDialog from './lib/components/ui/ConfirmDialog.svelte';
  import ToastRegion from './lib/components/ui/ToastRegion.svelte';
  import { AlertCircle } from '@lucide/svelte';
  // H003: the routed administrator console.
  import AdminConsole from './lib/components/admin/AdminConsole.svelte';
  import LoginScreen from './lib/components/auth/LoginScreen.svelte';
  import ForcePasswordChange from './lib/components/auth/ForcePasswordChange.svelte';

  const projectRoute = $derived(router.route.name === 'project' ? router.route : null);
  const projectTitle = $derived(
    projectRoute ? app.folders.find(folder => folder.id === projectRoute.folderId)?.name ?? 'Project' : ''
  );
  const shellTitle = $derived(
    router.route.name === 'connections'
      ? 'Connections · EggUI'
      : router.route.name === 'settings'
        ? 'Settings · EggUI'
        : router.route.name === 'space'
          ? 'Space · EggUI'
          : router.route.name === 'scheduled'
          ? 'Scheduled · EggUI'
        : router.route.name === 'groups'
          ? 'Group board · EggUI'
        : router.route.name === 'queue'
          ? 'Owner queue · EggUI'
        : router.route.name === 'tasks'
          ? 'Work items · EggUI'
        : router.route.name === 'admin'
          ? 'Administration · EggUI'
        : router.route.name === 'agents'
          ? 'Agents · EggUI'
        : projectRoute
          ? `${projectTitle} · EggUI`
          : app.currentConversation?.title
            ? `${app.currentConversation.title} · EggUI`
            : 'EggUI'
  );
  // H001: the shell only has a title once the session resolved.
  const title = $derived(
    !app.authResolved ? 'EggUI' : !app.session ? 'Sign in · EggUI' : shellTitle
  );

  $effect(() => {
    const route = router.route;
    if (app.booting || !app.online || !app.session) return;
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

{#if !app.authResolved}
  <p class="auth-wait" role="status">Checking the session…</p>
{:else if !app.session}
  <LoginScreen
    busy={app.authBusy}
    error={app.authError}
    onSubmit={(username, password) => void app.signIn(username, password)}
  />
{:else if app.session.account.must_change_password}
  <ForcePasswordChange
    busy={app.authBusy}
    error={app.authError}
    onSubmit={(currentPassword, newPassword) => void app.changePassword(currentPassword, newPassword)}
  />
{:else}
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
      {:else if router.route.name === 'space'}
        <SpacePage
          view={router.route.view}
          pageId={router.route.pageId}
          assetId={router.route.assetId}
          conversationId={router.route.conversationId}
        />
      {:else if router.route.name === 'settings'}
        <SettingsPage />
      {:else if router.route.name === 'scheduled'}
        <ScheduledTasksPage />
      {:else if router.route.name === 'groups'}
        <GroupBoard groupId={router.route.groupId} />
      {:else if router.route.name === 'queue'}
        <OwnerQueue />
      {:else if router.route.name === 'tasks'}
        <WorkItemsPage />
      {:else if router.route.name === 'admin'}
        <AdminConsole />
      {:else if router.route.name === 'agents'}
        <AgentsPage agentId={router.route.agentId} />
      {:else if projectRoute}
        <ProjectHome folderId={projectRoute.folderId} />
      {:else}
        <ChatWorkspace />
      {/if}
    </div>
  </div>
</div>

<NotificationPanel />
<PetLayer />
<CommandPalette />
<SearchDialog />
<ProjectSettingsDialog />
<WorkspaceManagerDialog />
<ToastRegion />
<MemoryEditor />
<ConfirmDialog />
{/if}
