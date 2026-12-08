<script lang="ts">
  import { app } from '../../app-state.svelte';
  import { adminTabFor, adminTabsForPermissions, type AdminTabId } from '../../admin-tabs';
  import { router } from '../../router.svelte';
  import AdminTabs from './AdminTabs.svelte';
  import AdminUsers from './AdminUsers.svelte';
  import AdminRoles from './AdminRoles.svelte';
  import AdminSessions from './AdminSessions.svelte';
  import AdminAudit from './AdminAudit.svelte';
  import AdminServer from './AdminServer.svelte';
  import AdminProviders from './AdminProviders.svelte';

  const sessionPermissions = $derived(app.session?.account.permissions ?? []);
  const availableTabs = $derived(adminTabsForPermissions(sessionPermissions));
  const activeTab = $derived(adminTabFor(
    router.route.name === 'admin' ? router.route.section : null,
    availableTabs
  ));
  const canReachConsole = $derived(
    sessionPermissions.includes('accounts.read') || sessionPermissions.includes('server.read')
  );

  function selectTab(tab: AdminTabId): void {
    router.navigate('/admin/' + tab);
  }
</script>

<main class="page-scroll admin-console-page">
  <div class="page-container">
    {#if !canReachConsole}
      <section class="card admin-forbidden" role="alert" aria-labelledby="admin-forbidden-title">
        <p class="eyebrow">Administration</p>
        <h1 id="admin-forbidden-title">Access forbidden</h1>
        <p>Your account needs accounts.read or server.read to open the administration console.</p>
      </section>
    {:else}
      <header class="page-header">
        <div>
          <p class="eyebrow">Control plane</p>
          <h1>Administration</h1>
          <p>Manage accounts and server control-plane settings. Account content is not shown here.</p>
        </div>
      </header>
      <AdminTabs tabs={availableTabs} active={activeTab} onselect={selectTab} />
      <div id="admin-panel" class="admin-panel" role="tabpanel" aria-labelledby={'admin-tab-' + activeTab} tabindex="0">
        {#if activeTab === 'users'}
          <AdminUsers />
        {:else if activeTab === 'roles'}
          <AdminRoles />
        {:else if activeTab === 'sessions'}
          <AdminSessions />
        {:else if activeTab === 'audit'}
          <AdminAudit />
        {:else if activeTab === 'providers'}
          <AdminProviders />
        {:else}
          <AdminServer />
        {/if}
      </div>
    {/if}
  </div>
</main>

<style>
  .admin-console-page .page-container { display: grid; gap: 1rem; }
  .admin-console-page .page-header { margin-bottom: 0; }
  .admin-console-page .admin-forbidden { display: grid; gap: .5rem; }
  .admin-forbidden h1, .admin-forbidden p { margin: 0; }
  .admin-forbidden p:last-child { color: var(--muted); }
  .admin-panel { min-width: 0; outline: none; }
</style>
