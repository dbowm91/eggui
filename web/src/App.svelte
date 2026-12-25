<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import type { Component } from 'svelte';
  import { app } from './lib/app-state.svelte';
  import { router } from './lib/router.svelte';
  import type { Route } from './lib/router.svelte';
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
  // The shell only has a title once the session resolved.
  const title = $derived(
    !app.authResolved ? 'EggUI' : !app.session ? 'Sign in · EggUI' : shellTitle
  );

  type RoutedPage = Component<any>;
  let PageComponent = $state<RoutedPage | null>(null);
  let routeLoading = $state(false);
  let routeLoadFailed = $state(false);
  let routeLoadAttempt = 0;
  let loadedRouteName: Route['name'] | null = null;
  let loadingRouteName: Route['name'] | null = null;
  let previousRoutePath: string | null = null;
  let previousRouteName: Route['name'] | null = null;
  let failedRouteAssets: string[] = [];
  let routeFocusPending = false;
  let routeFocusObserver: MutationObserver | null = null;

  async function importRoutePage(route: Route): Promise<RoutedPage> {
    switch (route.name) {
      case 'connections': return (await import('./lib/components/connections/ConnectionsPage.svelte')).default;
      case 'settings': return (await import('./lib/components/settings/SettingsPage.svelte')).default;
      case 'space': return (await import('./lib/components/space/SpacePage.svelte')).default;
      case 'scheduled': return (await import('./lib/components/scheduled/ScheduledTasksPage.svelte')).default;
      case 'agents': return (await import('./lib/components/agents/AgentsPage.svelte')).default;
      case 'groups': return (await import('./lib/components/agents/GroupBoard.svelte')).default;
      case 'queue': return (await import('./lib/components/agents/OwnerQueue.svelte')).default;
      case 'tasks': return (await import('./lib/components/tasks/WorkItemsPage.svelte')).default;
      case 'admin': return (await import('./lib/components/admin/AdminConsole.svelte')).default;
      case 'project': return (await import('./lib/components/project/ProjectHome.svelte')).default;
      case 'login': throw new Error('The sign-in screen is outside the app shell.');
      case 'chat': return (await import('./lib/components/chat/ChatWorkspace.svelte')).default;
    }
  }

  function isRouteAssetScript(url: string) {
    try {
      const parsed = new URL(url, window.location.href);
      return parsed.origin === window.location.origin
        && parsed.pathname.includes('/assets/')
        && parsed.pathname.endsWith('.js');
    } catch {
      return false;
    }
  }

  function loadRoutePage(route: Route) {
    const attempt = ++routeLoadAttempt;
    loadingRouteName = route.name;
    routeLoading = true;
    routeLoadFailed = false;
    failedRouteAssets = [];
    PageComponent = null;
    loadedRouteName = null;
    const existingResources = new Set(performance.getEntriesByType('resource').map(entry => entry.name));
    const failedAssets = new Set<string>();
    const onResourceError = (event: Event) => {
      const target = event.target;
      const url = target instanceof HTMLLinkElement ? target.href : target instanceof HTMLScriptElement ? target.src : '';
      if (url && isRouteAssetScript(url)) failedAssets.add(url);
    };
    window.addEventListener('error', onResourceError, true);
    void importRoutePage(route).then(component => {
      if (attempt === routeLoadAttempt && router.route.name === route.name) {
        PageComponent = component;
        loadedRouteName = route.name;
      }
    }).catch(() => {
      if (attempt === routeLoadAttempt && router.route.name === route.name) {
        routeLoadFailed = true;
        // WebKit can keep a failed module response cached across a reload and
        // serve it again without a request. Collect the failed same-origin
        // script URLs from resource error events and the resource timeline so
        // retry can refresh them.
        for (const entry of performance.getEntriesByType('resource')) {
          const resource = entry as PerformanceResourceTiming;
          if (!existingResources.has(resource.name)
            && resource.transferSize === 0
            && resource.decodedBodySize === 0
            && isRouteAssetScript(resource.name)) {
            failedAssets.add(resource.name);
          }
        }
        failedRouteAssets = [...failedAssets];
      }
    }).finally(() => {
      window.removeEventListener('error', onResourceError, true);
      if (attempt === routeLoadAttempt) {
        routeLoading = false;
        loadingRouteName = null;
      }
    });
  }

  async function retryRoutePageLoad() {
    // Refresh any failed chunk first so WebKit's memory cache holds a good
    // response before the new document imports it. Other browsers simply
    // reload into a fresh module map.
    await Promise.allSettled(failedRouteAssets.map(async (url) => {
      const response = await fetch(url, { cache: 'reload', credentials: 'same-origin' });
      await response.body?.cancel();
    }));
    window.location.reload();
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
    if (route.name === 'space') return {
      view: route.view,
      pageId: route.pageId,
      assetId: route.assetId,
      conversationId: route.conversationId
    };
    if (route.name === 'project') return { folderId: route.folderId };
    if (route.name === 'tasks') return {
      groupId: route.groupId,
      state: route.state,
      itemId: route.itemId
    };
    return {};
  });

  $effect(() => {
    const route = router.route;
    if (!app.authResolved || !app.session) {
      routeLoadAttempt += 1;
      loadedRouteName = null;
      loadingRouteName = null;
      PageComponent = null;
      routeLoading = false;
      routeLoadFailed = false;
      return;
    }
    if (route.name === 'login') {
      routeLoadAttempt += 1;
      loadedRouteName = null;
      loadingRouteName = null;
      PageComponent = null;
      routeLoading = false;
      routeLoadFailed = false;
      // The sign-in screen lives outside the app shell. A live session on the
      // login hash (for example after a reload) belongs in chat; a forced
      // password change keeps its hash until the password is changed.
      if (!app.session.account.must_change_password) {
        router.navigate('/chat');
      }
      return;
    }
    // A settings tab (or a parameter change inside another routed page) is a
    // prop change for the same page, not a new page: keep it mounted so its
    // drafts, pending writes and focus survive. The direct-routed build this
    // replaced also kept one component instance across those sections.
    if (route.name === loadedRouteName || route.name === loadingRouteName) return;
    loadRoutePage(route);
  });

  $effect(() => {
    const route = router.route;
    const path = router.path;
    if (app.booting || !app.session) return;
    const movedPages = previousRouteName !== null && previousRouteName !== route.name;
    if (previousRoutePath === null) previousRoutePath = path;
    else if (path !== previousRoutePath) {
      previousRoutePath = path;
      // A settings tab (or another parameter change inside one routed page)
      // keeps the focus that page moved. Only a different page puts focus on
      // the main content, so the new page starts at its top.
      if (movedPages) focusAfterRouteChange();
    }
    previousRouteName = route.name;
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
        {#if routeLoading}
          <div class="route-loading" role="status" aria-live="polite">Loading page…</div>
        {:else if routeLoadFailed}
          <section class="route-load-error" role="alert" aria-labelledby="route-load-error-title">
            <AlertCircle class="icon" aria-hidden="true" />
            <div>
              <h1 id="route-load-error-title">This page could not be loaded</h1>
              <p>The local page bundle failed to load. Your chat and saved data are unchanged.</p>
              <button class="btn btn--secondary btn--sm" type="button" onclick={() => void retryRoutePageLoad()}>Retry page load</button>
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
{/if}
