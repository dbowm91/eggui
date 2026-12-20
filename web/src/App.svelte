<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import type { Component } from 'svelte';
  import { app } from './lib/app-state.svelte';
  import { router } from './lib/router.svelte';
  import type { Route } from './lib/router.svelte';
  import ChatWorkspace from './lib/components/chat/ChatWorkspace.svelte';
  import CommandPalette from './lib/components/layout/CommandPalette.svelte';
  import ProjectSettingsDialog from './lib/components/layout/ProjectSettingsDialog.svelte';
  import WorkspaceManagerDialog from './lib/components/workspaces/WorkspaceManagerDialog.svelte';
  import SearchDialog from './lib/components/layout/SearchDialog.svelte';
  import Sidebar from './lib/components/layout/Sidebar.svelte';
  import TopBar from './lib/components/layout/TopBar.svelte';
  import NotificationPanel from './lib/components/layout/NotificationPanel.svelte';
  import PetLayer from './lib/components/pets/PetLayer.svelte';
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
        : router.route.name === 'groups'
          ? 'Group board · EggUI'
        : router.route.name === 'queue'
          ? 'Owner queue · EggUI'
        : router.route.name === 'agents'
          ? 'Agents · EggUI'
        : projectRoute
          ? `${projectTitle} · EggUI`
          : app.currentConversation?.title
            ? `${app.currentConversation.title} · EggUI`
            : 'EggUI'
  );

  type RoutedPage = Component<any>;
  let PageComponent = $state<RoutedPage | null>(null);
  let routeLoading = $state(false);
  let routeLoadFailed = $state(false);
  let routeLoadAttempt = 0;
  let previousRoutePath: string | null = null;
  let routeFocusPending = false;
  let routeFocusObserver: MutationObserver | null = null;

  async function importRoutePage(route: Route): Promise<RoutedPage> {
    switch (route.name) {
      case 'connections': return (await import('./lib/components/connections/ConnectionsPage.svelte')).default;
      case 'settings': return (await import('./lib/components/settings/SettingsPage.svelte')).default;
      case 'library': return (await import('./lib/components/library/LibraryPage.svelte')).default;
      case 'scheduled': return (await import('./lib/components/scheduled/ScheduledTasksPage.svelte')).default;
      case 'agents': return (await import('./lib/components/agents/AgentsPage.svelte')).default;
      case 'groups': return (await import('./lib/components/agents/GroupBoard.svelte')).default;
      case 'queue': return (await import('./lib/components/agents/OwnerQueue.svelte')).default;
      case 'project': return (await import('./lib/components/project/ProjectHome.svelte')).default;
      case 'chat': throw new Error('ChatWorkspace is loaded eagerly.');
    }
  }

  function loadRoutePage(route: Route) {
    const attempt = ++routeLoadAttempt;
    routeLoading = true;
    routeLoadFailed = false;
    PageComponent = null;
    void importRoutePage(route).then(component => {
      if (attempt === routeLoadAttempt) PageComponent = component;
    }).catch(() => {
      if (attempt === routeLoadAttempt) routeLoadFailed = true;
    }).finally(() => {
      if (attempt === routeLoadAttempt) routeLoading = false;
    });
  }

  function hasOpenDialog() {
    return Array.from(document.querySelectorAll<HTMLElement>('[role=dialog], [role=alertdialog], dialog[open]'))
      .some(element => element.getAttribute('aria-hidden') !== 'true'
        && getComputedStyle(element).display !== 'none'
        && getComputedStyle(element).visibility !== 'hidden'
        && element.getClientRects().length > 0);
  }

  function completeRouteFocus() {
    if (!routeFocusPending || hasOpenDialog()) return;
    routeFocusPending = false;
    routeFocusObserver?.disconnect();
    routeFocusObserver = null;
    document.getElementById('main-content')?.focus({ preventScroll: true });
  }

  function focusAfterRouteChange() {
    routeFocusPending = true;
    if (!routeFocusObserver) {
      routeFocusObserver = new MutationObserver(() => requestAnimationFrame(completeRouteFocus));
      routeFocusObserver.observe(document.body, {
        childList: true,
        subtree: true,
        attributes: true,
        attributeFilter: ['aria-hidden', 'data-state', 'open', 'style']
      });
    }
    requestAnimationFrame(completeRouteFocus);
  }

  const routedPageProps = $derived.by(() => {
    const route = router.route;
    if (route.name === 'agents') return { agentId: route.agentId };
    if (route.name === 'groups') return { groupId: route.groupId };
    if (route.name === 'project') return { folderId: route.folderId };
    return {};
  });

  $effect(() => {
    const route = router.route;
    if (route.name === 'chat') {
      routeLoadAttempt += 1;
      PageComponent = null;
      routeLoading = false;
      routeLoadFailed = false;
      return;
    }
    loadRoutePage(route);
  });

  $effect(() => {
    const route = router.route;
    const path = router.path;
    if (app.booting) return;
    if (previousRoutePath === null) previousRoutePath = path;
    else if (path !== previousRoutePath) {
      previousRoutePath = path;
      focusAfterRouteChange();
    }
    if (!app.online) return;
    untrack(() => void app.onRouteChange(route));
  });

  onMount(() => {
    void app.start();
    return () => {
      routeFocusObserver?.disconnect();
      routeFocusObserver = null;
      app.dispose();
    };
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
          <div class="app-banner-copy">
            <strong>Local server unavailable</strong>
            <p>{app.bootError}</p>
          </div>
          <button class="btn btn--secondary btn--sm" type="button" disabled={app.retrying} onclick={() => void app.retryConnection()}>{app.retrying ? 'Retrying…' : 'Retry'}</button>
        </div>
      {:else if !app.online && app.offlineReason}
        <div class="app-banner" role="status" aria-live="polite">
          <AlertCircle class="icon" aria-hidden="true" />
          <div class="app-banner-copy">
            <strong>{app.offlineReason === 'browser-offline' ? 'Browser offline' : 'Local server unavailable'}</strong>
            <p>{app.offlineReason === 'browser-offline' ? 'The browser is offline. Reconnect, then retry the local server check.' : 'The browser is online, but the local server health check did not succeed.'}</p>
          </div>
          <button class="btn btn--secondary btn--sm" type="button" disabled={app.retrying} onclick={() => void app.retryConnection()}>{app.retrying ? 'Retrying…' : 'Retry'}</button>
        </div>
      {/if}
      <div class="routed-page-host" aria-busy={routeLoading ? 'true' : 'false'}>
        {#if router.route.name === 'chat'}
          <ChatWorkspace />
        {:else if routeLoading}
          <div class="route-loading" role="status" aria-live="polite">Loading page…</div>
        {:else if routeLoadFailed}
          <section class="route-load-error" role="alert" aria-labelledby="route-load-error-title">
            <AlertCircle class="icon" aria-hidden="true" />
            <div>
              <h1 id="route-load-error-title">This page could not be loaded</h1>
              <p>The local page bundle failed to load. Your chat and saved data are unchanged.</p>
              <button class="btn btn--secondary btn--sm" type="button" onclick={() => loadRoutePage(router.route)}>Retry page load</button>
            </div>
          </section>
        {:else if PageComponent}
          <PageComponent {...routedPageProps} />
        {/if}
      </div>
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
