<script lang="ts">
  import { onMount } from 'svelte';
  import { app } from '../../app-state.svelte';
  import { adminErrorText } from '../../admin-api';
  import { createAdminRole, deleteAdminRole, listAdminRoles, updateAdminRole } from '../../admin-control';
  import { adminPermissionOptions } from '../../admin-tabs';
  import type { AdminRole, CreateRoleRequest } from '../../client-api.generated';

  interface RoleDraft {
    name: string;
    permissions: string[];
  }

  let roles = $state<AdminRole[]>([]);
  let roleDrafts = $state<Record<string, RoleDraft>>({});
  let createName = $state('');
  let createPermissions = $state<string[]>([]);
  let loading = $state(true);
  let loadError = $state('');
  let actionError = $state('');
  let notice = $state('');
  let busy = $state(false);

  const canWriteRoles = $derived(app.session?.account.permissions.includes('roles.write') ?? false);

  onMount(() => { void loadRoles(); });

  async function loadRoles(): Promise<void> {
    loading = true;
    loadError = '';
    try {
      const response = await listAdminRoles();
      roles = response.roles;
      const drafts: Record<string, RoleDraft> = {};
      for (const role of roles) drafts[role.id] = { name: role.name, permissions: [...role.permissions] };
      roleDrafts = drafts;
    } catch (cause) {
      loadError = adminErrorText(cause, 'Roles could not be loaded.');
    } finally {
      loading = false;
    }
  }

  function draftFor(role: AdminRole): RoleDraft {
    return roleDrafts[role.id] ?? { name: role.name, permissions: role.permissions };
  }

  function roleDirty(role: AdminRole): boolean {
    const draft = draftFor(role);
    return draft.name !== role.name || sorted(draft.permissions) !== sorted(role.permissions);
  }

  function sorted(values: string[]): string {
    return [...values].sort().join('\u0000');
  }

  function setCreatePermission(permission: string, checked: boolean): void {
    createPermissions = checked
      ? [...new Set([...createPermissions, permission])]
      : createPermissions.filter(value => value !== permission);
  }

  function setRolePermission(role: AdminRole, permission: string, checked: boolean): void {
    if (role.builtin || busy) return;
    const draft = draftFor(role);
    const permissions = checked
      ? [...new Set([...draft.permissions, permission])]
      : draft.permissions.filter(value => value !== permission);
    roleDrafts = { ...roleDrafts, [role.id]: { ...draft, permissions } };
  }

  async function handleCreate(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (busy) return;
    const input: CreateRoleRequest = { name: createName.trim(), permissions: [...createPermissions] };
    busy = true;
    actionError = '';
    notice = '';
    try {
      const response = await createAdminRole(input);
      notice = 'Custom role “' + response.role.name + '” created.';
      createName = '';
      createPermissions = [];
      await loadRoles();
    } catch (cause) {
      actionError = adminErrorText(cause, 'The role could not be created.');
    } finally {
      busy = false;
    }
  }

  async function saveRole(role: AdminRole): Promise<void> {
    if (busy || role.builtin || !roleDirty(role)) return;
    busy = true;
    actionError = '';
    notice = '';
    const draft = draftFor(role);
    try {
      const response = await updateAdminRole(role.id, {
        name: draft.name.trim(),
        permissions: draft.permissions,
        updated_at_ms: role.updated_at_ms
      });
      roles = roles.map(item => item.id === role.id ? response.role : item);
      roleDrafts = { ...roleDrafts, [role.id]: { name: response.role.name, permissions: [...response.role.permissions] } };
      notice = 'Role updated.';
    } catch (cause) {
      actionError = adminErrorText(cause, 'The role could not be updated.');
    } finally {
      busy = false;
    }
  }

  async function removeRole(role: AdminRole): Promise<void> {
    if (busy || role.builtin || role.member_count > 0) return;
    if (!window.confirm('Delete the custom role “' + role.name + '”?')) return;
    busy = true;
    actionError = '';
    notice = '';
    try {
      await deleteAdminRole(role.id);
      roles = roles.filter(item => item.id !== role.id);
      const { [role.id]: removed, ...remaining } = roleDrafts;
      void removed;
      roleDrafts = remaining;
      notice = 'Role deleted.';
    } catch (cause) {
      actionError = adminErrorText(cause, 'The role could not be deleted.');
    } finally {
      busy = false;
    }
  }
</script>

<section class="admin-roles-page" aria-labelledby="admin-roles-heading">
  <header class="admin-tab-header">
    <div>
      <h2 id="admin-roles-heading">Roles</h2>
      <p>Built-in roles are read-only. Custom permissions are validated by the server.</p>
    </div>
    <button class="btn btn--secondary" type="button" disabled={loading || busy} onclick={() => void loadRoles()}>
      {loading ? 'Refreshing…' : 'Refresh roles'}
    </button>
  </header>

  {#if canWriteRoles}
  <section class="card admin-role-create" aria-labelledby="admin-role-create-heading">
    <div>
      <h3 id="admin-role-create-heading">Create custom role</h3>
      <p>Choose only permissions this role should receive.</p>
    </div>
    <form onsubmit={handleCreate}>
      <label class="field">
        <span>Role name</span>
        <input class="input" name="role_name" autocomplete="off" bind:value={createName} required />
      </label>
      <fieldset class="permission-fieldset" disabled={busy}>
        <legend>Permissions</legend>
        <div class="permission-grid">
          {#each adminPermissionOptions as permission (permission.value)}
            <label class="permission-option">
              <input type="checkbox" checked={createPermissions.includes(permission.value)} onchange={event => setCreatePermission(permission.value, event.currentTarget.checked)} />
              <span>{permission.label}</span>
            </label>
          {/each}
        </div>
      </fieldset>
      <button class="btn btn--primary" type="submit" disabled={busy}>{busy ? 'Saving…' : 'Create role'}</button>
    </form>
  </section>
  {:else}
    <p>You have read-only role access; creating or editing roles requires roles.write.</p>
  {/if}

  {#if actionError}<p class="admin-roles-error" role="alert">{actionError}</p>{/if}
  {#if notice}<p role="status" aria-live="polite">{notice}</p>{/if}
  {#if loading && roles.length === 0}<p role="status" aria-live="polite">Loading roles…</p>{/if}
  {#if loadError}
    <section class="card admin-roles-error-card" role="alert">
      <p>{loadError}</p>
      <button class="btn btn--secondary" type="button" disabled={loading} onclick={() => void loadRoles()}>Try again</button>
    </section>
  {/if}
  {#if roles.length === 0 && !loading && !loadError}
    <section class="card admin-roles-empty">
      <h3>No roles returned</h3>
      <p>Create a custom role above or refresh the role list.</p>
    </section>
  {:else if roles.length > 0}
    <div class="admin-role-list">
      {#each roles as role (role.id)}
        {@const draft = draftFor(role)}
        <section class="card admin-role-card" aria-labelledby={'role-heading-' + role.id}>
          <header class="admin-role-card-header">
            <div>
              <p class="admin-role-kind">{role.builtin ? 'Built-in role' : 'Custom role'}</p>
              <h3 id={'role-heading-' + role.id}>{role.name}</h3>
              <p>{role.member_count} {role.member_count === 1 ? 'member' : 'members'}</p>
            </div>
            {#if !role.builtin}
              <div class="admin-role-actions">
                <button class="btn btn--secondary" type="button" disabled={busy || !canWriteRoles || !roleDirty(role)} onclick={() => void saveRole(role)}>Save changes</button>
                <button class="btn btn--secondary" type="button" disabled={busy || !canWriteRoles || role.member_count > 0} aria-describedby={'role-delete-note-' + role.id} onclick={() => void removeRole(role)}>Delete role</button>
              </div>
            {:else}
              <span class="admin-role-immutable">Immutable</span>
            {/if}
          </header>
          {#if !role.builtin}
            <label class="field admin-role-name-field">
              <span>Role name</span>
              <input class="input" value={draft.name} oninput={event => { roleDrafts = { ...roleDrafts, [role.id]: { ...draft, name: event.currentTarget.value } }; }} />
            </label>
          {/if}
          <fieldset class="permission-fieldset" disabled={role.builtin || busy || !canWriteRoles}>
            <legend>Permissions</legend>
            <div class="permission-grid">
              {#each adminPermissionOptions as permission (permission.value)}
                <label class="permission-option">
                  <input type="checkbox" checked={draft.permissions.includes(permission.value)} disabled={role.builtin || busy || !canWriteRoles} onchange={event => setRolePermission(role, permission.value, event.currentTarget.checked)} />
                  <span>{permission.label}</span>
                </label>
              {/each}
            </div>
          </fieldset>
          {#if !role.builtin && role.member_count > 0}
            <p id={'role-delete-note-' + role.id} class="admin-role-delete-note">A role with members cannot be deleted.</p>
          {/if}
        </section>
      {/each}
    </div>
  {/if}
</section>

<style>
  .admin-roles-page { display: grid; gap: 1rem; }
  .admin-tab-header, .admin-role-card-header { display: flex; align-items: flex-start; justify-content: space-between; gap: 1rem; flex-wrap: wrap; }
  .admin-tab-header h2, .admin-role-create h3, .admin-role-card h3, .admin-roles-empty h3 { margin: 0; }
  .admin-tab-header p, .admin-role-create p, .admin-role-card-header p, .admin-roles-empty p, .admin-role-delete-note { margin: .35rem 0 0; color: var(--muted); }
  .admin-role-create, .admin-role-create form, .admin-role-list, .admin-role-card { display: grid; gap: 1rem; }
  .admin-role-create form { grid-template-columns: minmax(12rem, 1fr) auto; align-items: end; }
  .admin-role-create .permission-fieldset { grid-column: 1 / -1; }
  .permission-fieldset { min-width: 0; margin: 0; padding: .75rem; border: 1px solid var(--border); border-radius: .5rem; }
  .permission-fieldset legend { padding: 0 .25rem; font-weight: 600; }
  .permission-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(13rem, 1fr)); gap: .5rem .75rem; }
  .permission-option { display: flex; align-items: flex-start; gap: .5rem; }
  .permission-option input { margin-top: .2rem; }
  .admin-role-kind { font-size: var(--fs-base); text-transform: uppercase; letter-spacing: .04em; }
  .admin-role-actions { display: flex; gap: .5rem; flex-wrap: wrap; }
  .admin-role-immutable { color: var(--muted); font-size: var(--fs-lg); }
  .admin-role-name-field { max-width: 28rem; }
  .admin-roles-error, .admin-role-delete-note { margin: 0; }
  .admin-roles-error, .admin-roles-error-card { color: var(--danger, #a32d2d); }
  .admin-roles-error-card { display: flex; align-items: center; justify-content: space-between; gap: 1rem; }
  .admin-roles-error-card p { margin: 0; }
  .admin-roles-empty { display: grid; gap: .5rem; }
  @media (max-width: 640px) { .admin-role-create form { grid-template-columns: 1fr; } .admin-roles-error-card { align-items: flex-start; flex-direction: column; } }
</style>
