<script lang="ts">
  import { DropdownMenu } from 'bits-ui';
  import {
    Archive,
    ArchiveRestore,
    Boxes,
    Cable,
    CalendarClock,
    ChevronDown,
    ChevronUp,
    Folder,
    FolderMinus,
    LayoutList,
    ClipboardList,
    ShieldCheck,
    Library,
    LoaderCircle,
    LogOut,
    MoreHorizontal,
    Pencil,
    Pin,
    PinOff,
    Plus,
    Search,
    Settings,
    SquarePen,
    Trash2
  } from '@lucide/svelte';
  import { onMount, tick } from 'svelte';
  import { app } from '../../app-state.svelte';
  import { router } from '../../router.svelte';
  import { scheduledState } from '../../scheduled-state.svelte';
  import { ownerQueueState } from '../../owner-queue-state.svelte';
  import NotificationBell from './NotificationBell.svelte';
  import { formatAbsoluteTimestamp } from '../../format';
  import type { BotRecord, Conversation, Folder as Project } from '../../api';
  import {
    PROJECT_CHAT_PREVIEW,
    RECENT_LOAD_LIMIT,
    RECENT_VISIBLE_LIMIT,
    visibleRecents
  } from '../../sidebar-preferences';
  import { projectSettings } from '../../project-settings.svelte';
  import Button from '../ui/Button.svelte';
  import ProjectIcon from './ProjectIcon.svelte';
  import SidebarSection from './SidebarSection.svelte';
  import BotSidebarRow from '../bots/BotSidebarRow.svelte';

  let { scope = 'sidebar' }: { scope?: string } = $props();

  // H001: the owner menu names the signed-in account.
  const accountName = $derived(app.session?.account.display_name ?? 'You');
  const accountUsername = $derived(app.session?.account.username ?? '');
  const accountInitial = $derived(accountName.slice(0, 1).toUpperCase() || 'Y');

  let folderInputOpen = $state(false);
  let folderName = $state('');
  let newProjectName = $state('');
  // Which chat's action menu is open, if any. The menu lists the projects a
  // chat can move to, so it is closed once a project has been made from it.
  let conversationMenuId = $state<string | null>(null);
  let folderInputEl = $state<HTMLInputElement | null>(null);
  let renameEl = $state<HTMLInputElement | null>(null);
  let newProjectNameEl = $state<HTMLInputElement | null>(null);
  let recentsExpanded = $state(false);
  let expandedFor: string | null = null;
  // The menu content is portaled, so the trigger is captured when it is clicked;
  // the workspace manager returns focus to this exact element.
  let profileTrigger: HTMLElement | null = null;

  const recents = $derived(app.recentConversations);
  const unpinnedProjects = $derived(app.unpinnedProjects);
  const visible = $derived(visibleRecents(recents, recentsExpanded));
  const hasMore = $derived(recents.length > RECENT_VISIBLE_LIMIT);
  const atLoadCap = $derived(app.conversations.length >= RECENT_LOAD_LIMIT);
  const hasPinned = $derived(app.pinnedProjects.length > 0 || app.pinnedConversations.length > 0);

  // Reveal the selected chat when a deep link or palette jump lands outside the
  // collapsed slice. Only reacts to a selection change, so "Show less" wins.
  $effect(() => {
    const id = app.selectedConversationId;
    const items = recents;
    if (!id || expandedFor === id) return;
    const index = items.findIndex(item => item.id === id);
    if (index < 0) return;
    expandedFor = id;
    if (index < RECENT_VISIBLE_LIMIT) return;
    recentsExpanded = true;
    requestAnimationFrame(() => {
      const row = document.querySelector<HTMLElement>(`[data-conversation-id="${id}"]`);
      row?.scrollIntoView({ block: 'nearest' });
    });
  });

  // The portalled menu keeps focus on its trigger, so the content never sees
  // the owner's Escape. Close on the window instead, which is the contract the
  // row menu had before it moved to a portal.
  function onWindowKeydown(event: KeyboardEvent) {
    if (event.key !== 'Escape' || !conversationMenuId) return;
    event.preventDefault();
    conversationMenuId = null;
  }

  // A portal can mount after the menu-open callback. Wait for the open row and
  // its input to render before moving keyboard focus into the project form.
  $effect(() => {
    const openMenuId = conversationMenuId;
    if (!openMenuId) return;
    void tick().then(() => {
      requestAnimationFrame(() => {
        if (conversationMenuId === openMenuId) newProjectNameEl?.focus();
      });
    });
  });

  // Focus the inline rename input once it replaces the project name.
  $effect(() => {
    if (!app.projectRenameId) return;
    void tick().then(() => {
      renameEl?.focus();
      renameEl?.select();
    });
  });

  async function createFolder(event: SubmitEvent) {
    event.preventDefault();
    await app.createFolder(folderName);
    folderName = '';
    folderInputOpen = false;
    app.openSidebarSection('projects');
  }

  async function createProjectAndMove(event: SubmitEvent, conversationId: string) {
    event.preventDefault();
    const name = newProjectName.trim();
    if (!name) return;
    // The menu closes as soon as the project is asked for, and the name is
    // cleared with it. The menu lists the projects the chat can move to, so
    // a menu left open over the chat would carry the new project's name
    // inside the row the chat sits in.
    conversationMenuId = null;
    newProjectName = '';
    if (!(await app.createProjectForConversation(conversationId, name))) {
      // The project was not made, so the owner gets their name back.
      newProjectName = name;
    }
  }

  async function toggleFolderForm() {
    app.openSidebarSection('projects');
    folderInputOpen = !folderInputOpen;
    if (folderInputOpen) {
      await tick();
      folderInputEl?.focus();
    }
  }

  onMount(() => ownerQueueState.attach());

</script>

<svelte:window onkeydowncapture={onWindowKeydown} />

{#snippet conversationRow(item: Conversation)}
  {@const generating = app.selectedConversationId === item.id ? app.isGenerating : item.generating === true}
  <li>
    <div class="conversation-row" class:is-selected={app.selectedConversationId === item.id}>
      <button
        class="conversation-link"
        type="button"
        data-conversation-id={item.id}
        aria-current={app.selectedConversationId === item.id ? 'page' : undefined}
        title={formatAbsoluteTimestamp(item.updated_at_ms)}
        onclick={() => app.openConversation(item.id)}
      >
        <span class="conversation-title-line">
          <span class="conversation-title">{item.title}</span>
          {#if generating}
            <span class="conversation-spinner" title="Generating">
              <LoaderCircle class="icon-sm spin" aria-hidden="true" />
              <span class="sr-only">Generating</span>
            </span>
          {/if}
        </span>
      </button>
      <button
        class="btn btn--ghost btn--icon btn--sm conversation-pin"
        class:is-pinned={item.pinned}
        type="button"
        aria-label={item.pinned ? 'Unpin chat' : 'Pin chat'}
        aria-pressed={item.pinned}
        title={item.pinned ? 'Unpin chat' : 'Pin chat'}
        onclick={() => void app.setPinnedFor(item.id, !item.pinned)}
      >
        <Pin class="icon-sm" aria-hidden="true" />
      </button>
      <DropdownMenu.Root
        open={conversationMenuId === item.id}
        onOpenChange={(open) => { conversationMenuId = open ? item.id : null; }}
      >
        <DropdownMenu.Trigger
          class="btn btn--ghost btn--icon btn--sm conversation-menu"
          aria-label="Actions for {item.title}"
        >
          <MoreHorizontal class="icon-sm" aria-hidden="true" />
        </DropdownMenu.Trigger>
        <DropdownMenu.Portal>
          <DropdownMenu.Content
            class="menu-content conversation-menu-content"
            sideOffset={4}
            align="end"
            collisionPadding={10}
            onOpenAutoFocus={(event) => event.preventDefault()}
          >
          <DropdownMenu.Item class="menu-item" onclick={() => void app.beginRename(item.id, item.title)}>
            <Pencil class="icon-sm" aria-hidden="true" /> Rename
          </DropdownMenu.Item>
          <DropdownMenu.Item class="menu-item" onclick={() => void app.setPinnedFor(item.id, !item.pinned)}>
            {#if item.pinned}
              <PinOff class="icon-sm" aria-hidden="true" /> Unpin
            {:else}
              <Pin class="icon-sm" aria-hidden="true" /> Pin
            {/if}
          </DropdownMenu.Item>
          <DropdownMenu.Separator class="menu-separator" />
          {#if item.folder_id}
            <DropdownMenu.Item class="menu-item" onclick={() => void app.moveConversationToFolder(item.id, '')}>
              <FolderMinus class="icon-sm" aria-hidden="true" /> Remove from project
            </DropdownMenu.Item>
            <DropdownMenu.Separator class="menu-separator" />
          {/if}
          <DropdownMenu.Group>
            {#if app.folders.some(folder => folder.id !== item.folder_id)}
              <DropdownMenu.GroupHeading class="menu-label">Move to project</DropdownMenu.GroupHeading>
              {#each app.folders.filter(folder => folder.id !== item.folder_id) as folder (folder.id)}
                <DropdownMenu.Item class="menu-item" onclick={() => void app.moveConversationToFolder(item.id, folder.id)}>
                  <Folder class="icon-sm" aria-hidden="true" /> {folder.name}
                </DropdownMenu.Item>
              {/each}
            {/if}
            <DropdownMenu.GroupHeading class="menu-label">New Project</DropdownMenu.GroupHeading>
            <form class="menu-project-create" onsubmit={(event) => void createProjectAndMove(event, item.id)}>
              <input
                class="input menu-project-create-input"
                bind:this={newProjectNameEl}
                bind:value={newProjectName}
                maxlength="80"
                placeholder="Project name"
                aria-label="New project name"
                required
                onkeydown={(event) => event.stopPropagation()}
              />
              <Button variant="secondary" size="sm" type="submit" class="menu-project-create-button">NEW</Button>
            </form>
          </DropdownMenu.Group>
          <DropdownMenu.Separator class="menu-separator" />
          <DropdownMenu.Item class="menu-item" onclick={() => void app.toggleArchivedFor(item.id)}>
            {#if item.archived}
              <ArchiveRestore class="icon-sm" aria-hidden="true" /> Restore
            {:else}
              <Archive class="icon-sm" aria-hidden="true" /> Archive
            {/if}
          </DropdownMenu.Item>
          <DropdownMenu.Item class="menu-item menu-item--danger" onclick={() => void app.deleteConversation(item.id, item.title)}>
            <Trash2 class="icon-sm" aria-hidden="true" /> Delete
          </DropdownMenu.Item>
          </DropdownMenu.Content>
        </DropdownMenu.Portal>
      </DropdownMenu.Root>
    </div>
  </li>
{/snippet}

{#snippet projectRow(folder: Project)}
  {@const expanded = app.projectChatLimits[folder.id] ?? 0}
  {@const chats = expanded > 0 ? app.projectChats(folder.id) : []}
  <li class="project-row" data-project-id={folder.id}>
    <div class="project-row-main">
      {#if app.projectRenameId === folder.id}
        <form class="project-rename" onsubmit={(event) => void app.saveProjectRename(event)}>
          <input
            class="input"
            bind:this={renameEl}
            bind:value={app.projectRenameDraft}
            maxlength="80"
            aria-label="Project name"
            onkeydown={(event) => { if (event.key === 'Escape') { event.preventDefault(); app.cancelProjectRename(); } }}
            onblur={() => app.cancelProjectRename()}
          />
        </form>
      {:else}
        <button
          class="project-link"
          type="button"
          aria-expanded={expanded > 0}
          aria-controls="{scope}-project-{folder.id}"
          onclick={() => app.toggleProjectChats(folder.id)}
        >
          <ProjectIcon icon={folder.icon} color={folder.color} />
          <span class="project-name">{folder.name}</span>
        </button>
        <button
          class="btn btn--ghost btn--icon btn--sm project-action"
          type="button"
          aria-label="New chat in {folder.name}"
          title="New chat in {folder.name}"
          onclick={() => void app.newConversationInFolder(folder.id)}
        >
          <SquarePen class="icon-sm" aria-hidden="true" />
        </button>
        <DropdownMenu.Root>
          <DropdownMenu.Trigger
            class="btn btn--ghost btn--icon btn--sm project-menu"
            aria-label="Project actions for {folder.name}"
          >
            <MoreHorizontal class="icon-sm" aria-hidden="true" />
          </DropdownMenu.Trigger>
          <DropdownMenu.ContentStatic class="menu-content menu-content--static">
            <DropdownMenu.Item
              class="menu-item"
              onclick={() => { app.closeSidebar(); router.navigate(`/project/${encodeURIComponent(folder.id)}`); }}
            >
              <LayoutList class="icon-sm" aria-hidden="true" /> Project home
            </DropdownMenu.Item>
            <DropdownMenu.Item class="menu-item" onclick={() => app.beginProjectRename(folder.id)}>
              <Pencil class="icon-sm" aria-hidden="true" /> Rename
            </DropdownMenu.Item>
            <DropdownMenu.Item class="menu-item" onclick={() => { app.closeSidebar(); projectSettings.openFor(folder.id); }}>
              <Settings class="icon-sm" aria-hidden="true" /> Project settings
            </DropdownMenu.Item>
            <DropdownMenu.Item class="menu-item" onclick={() => void app.setProjectPinned(folder.id, !folder.pinned)}>
              {#if folder.pinned}
                <PinOff class="icon-sm" aria-hidden="true" /> Unpin project
              {:else}
                <Pin class="icon-sm" aria-hidden="true" /> Pin project
              {/if}
            </DropdownMenu.Item>
            <DropdownMenu.Separator class="menu-separator" />
            <DropdownMenu.Item class="menu-item menu-item--danger" onclick={() => void app.deleteProject(folder.id)}>
              <Trash2 class="icon-sm" aria-hidden="true" /> Delete project
            </DropdownMenu.Item>
          </DropdownMenu.ContentStatic>
        </DropdownMenu.Root>
      {/if}
    </div>
    {#if expanded > 0}
      <div class="project-chats" id="{scope}-project-{folder.id}">
        {#if chats.length}
          <ul class="conversation-list">
            {#each chats.slice(0, expanded) as chat (chat.id)}
              {@render conversationRow(chat)}
            {/each}
          </ul>
        {:else}
          <p class="project-chats-empty">No recent chats.</p>
          <button
            type="button"
            class="project-chats-toggle"
            onclick={() => { app.closeSidebar(); router.navigate(`/project/${encodeURIComponent(folder.id)}`); }}
          >
            <LayoutList class="icon-sm" aria-hidden="true" /> Open project home
          </button>
        {/if}
        {#if chats.length > PROJECT_CHAT_PREVIEW || expanded > PROJECT_CHAT_PREVIEW}
          <div class="project-chats-controls">
            {#if expanded < chats.length}
              <button type="button" class="project-chats-toggle" onclick={() => app.showMoreProjectChats(folder.id)}>
                <span>More</span><ChevronDown class="icon-sm" aria-hidden="true" />
              </button>
            {/if}
            {#if expanded > PROJECT_CHAT_PREVIEW}
              <button type="button" class="project-chats-toggle" onclick={() => app.showLessProjectChats(folder.id)}>
                <span>Less</span><ChevronUp class="icon-sm" aria-hidden="true" />
              </button>
            {/if}
          </div>
        {/if}
      </div>
    {/if}
  </li>
{/snippet}

{#snippet botRow(bot: BotRecord)}
  <BotSidebarRow {bot} />
{/snippet}

{#snippet projectCreateForm()}
  <form class="inline-actions folder-create-form" onsubmit={createFolder}>
    <input
      class="input"
      bind:value={folderName}
      bind:this={folderInputEl}
      maxlength="80"
      placeholder="Project name"
      aria-label="Project name"
      required
    />
    <Button variant="secondary" size="sm" type="submit">Add</Button>
  </form>
{/snippet}

<div class="sidebar-content">
  <div class="sidebar-body">
    <div class="sidebar-primary-band">
      <div class="sidebar-primary">
        <Button variant="primary" onclick={() => void app.newConversation()}>
          <Plus class="icon-sm" aria-hidden="true" /> New chat
        </Button>
      </div>

      <button
        class="btn btn--ghost sidebar-search"
        type="button"
        aria-label="Search chats"
        title="Search chats"
        onclick={() => app.openSearchDialog()}
      >
        <Search class="icon-sm" aria-hidden="true" />
      </button>
    </div>

    <div class="sidebar-nav">
      <button
        class="nav-row"
        class:is-current={router.route.name === 'agents' || router.route.name === 'groups'}
        type="button"
        aria-current={router.route.name === 'agents' || router.route.name === 'groups' ? 'page' : undefined}
        onclick={() => { app.closeSidebar(); window.location.hash = '/agents'; }}
      >
        <Boxes class="icon-sm" aria-hidden="true" /> Agents
        {#if ownerQueueState.attentionCount > 0}
          <span class="menu-meta" aria-label={ownerQueueState.attentionCount + ' items need an owner decision'}>{ownerQueueState.attentionCount}</span>
        {/if}
      </button>
      <button
        class="nav-row"
        class:is-current={router.route.name === 'queue'}
        type="button"
        aria-current={router.route.name === 'queue' ? 'page' : undefined}
        onclick={() => { app.closeSidebar(); window.location.hash = '/queue'; }}
      >
        <LayoutList class="icon-sm" aria-hidden="true" /> Owner queue
      </button>
      <button
        class="nav-row"
        class:is-current={router.route.name === 'settings'}
        type="button"
        aria-current={router.route.name === 'settings' ? 'page' : undefined}
        onclick={() => { app.closeSidebar(); window.location.hash = '/settings'; }}
      >
        <Settings class="icon-sm" aria-hidden="true" /> Settings
      </button>
      <button
        class="nav-row"
        class:is-current={router.route.name === 'tasks'}
        type="button"
        aria-current={router.route.name === 'tasks' ? 'page' : undefined}
        onclick={() => { app.closeSidebar(); window.location.hash = '/tasks'; }}
      >
        <ClipboardList class="icon-sm" aria-hidden="true" /> Work items
      </button>
      <!-- H003: show administration only when the session has a console read capability. -->
      {#if app.session?.account.permissions.some(permission => permission === 'accounts.read' || permission === 'server.read')}
        <button
          class="nav-row"
          class:is-current={router.route.name === 'admin'}
          type="button"
          aria-current={router.route.name === 'admin' ? 'page' : undefined}
          onclick={() => { app.closeSidebar(); window.location.hash = '/admin'; }}
        >
          <ShieldCheck class="icon-sm" aria-hidden="true" /> Administration
        </button>
      {/if}
      <button
        class="nav-row"
        class:is-current={router.route.name === 'space' && router.route.view === 'pages'}
        type="button"
        aria-current={router.route.name === 'space' && router.route.view === 'pages' ? 'page' : undefined}
        onclick={() => { app.closeSidebar(); router.navigate('/space/pages'); }}
      >
        <Library class="icon-sm" aria-hidden="true" /> Pages
      </button>
      <button
        class="nav-row"
        class:is-current={router.route.name === 'space' && router.route.view === 'files'}
        type="button"
        aria-current={router.route.name === 'space' && router.route.view === 'files' ? 'page' : undefined}
        onclick={() => { app.closeSidebar(); router.navigate('/space/files'); }}
      >
        <Library class="icon-sm" aria-hidden="true" /> Library
      </button>
      <button
        class="nav-row"
        class:is-current={router.route.name === 'scheduled'}
        type="button"
        aria-current={router.route.name === 'scheduled' ? 'page' : undefined}
        onclick={() => { app.closeSidebar(); window.location.hash = '/scheduled'; }}
      >
        <CalendarClock class="icon-sm" aria-hidden="true" /> Scheduled
        {#if scheduledState.needsAttentionCount > 0}
          <span class="nav-dot" aria-label="{scheduledState.needsAttentionCount} task needs attention"></span>
        {/if}
      </button>
      <NotificationBell placement="sidebar" />
      <button class="nav-row" type="button" onclick={() => app.toggleShowArchived()}>
        {#if app.showArchived}
          <ArchiveRestore class="icon-sm" aria-hidden="true" /> Hide archive
        {:else}
          <Archive class="icon-sm" aria-hidden="true" /> Show archive
        {/if}
      </button>
      {#if app.activeBots.length}
        <hr class="sidebar-bots-divider" aria-hidden="true" />
        {#each app.activeBots as bot (bot.id)}
          {@render botRow(bot)}
        {/each}
      {/if}
    </div>

    {#if hasPinned}
      <SidebarSection
        id="{scope}-pinned"
        title="Pinned"
        label="Pinned conversations"
        open={app.sidebarSections.pinned}
        ontoggle={() => app.toggleSidebarSection('pinned')}
      >
        <ul class="conversation-list">
          {#each app.pinnedProjects as folder (folder.id)}
            {@render projectRow(folder)}
          {/each}
          {#each app.pinnedConversations as item (item.id)}
            {@render conversationRow(item)}
          {/each}
        </ul>
      </SidebarSection>
    {/if}

    {#if unpinnedProjects.length}
      <SidebarSection
        id="{scope}-projects"
        title="Projects"
        open={app.sidebarSections.projects}
        ontoggle={() => app.toggleSidebarSection('projects')}
      >
        {#snippet action()}
          <button type="button" aria-label="Create project" title="Create project" onclick={() => void toggleFolderForm()}>
            <Plus class="icon-sm" aria-hidden="true" />
          </button>
        {/snippet}
        {#if folderInputOpen}
          {@render projectCreateForm()}
        {/if}
        <ul class="project-list">
          {#each unpinnedProjects as folder (folder.id)}
            {@render projectRow(folder)}
          {/each}
        </ul>
      </SidebarSection>
    {:else if !app.booting}
      <section class="sidebar-section sidebar-projects-empty" aria-label="Projects">
        <p class="sidebar-label"><span>Projects</span></p>
        {@render projectCreateForm()}
      </section>
    {/if}

    {#if recents.length}
      <SidebarSection
        id="{scope}-recents"
        title="Recents"
        label="Recent conversations"
        open={app.sidebarSections.recents}
        ontoggle={() => app.toggleSidebarSection('recents')}
      >
        <ul class="conversation-list" id="{scope}-recents-list">
          {#each visible as item (item.id)}
            {@render conversationRow(item)}
          {/each}
        </ul>
        {#if hasMore}
          <button
            class="sidebar-more"
            type="button"
            aria-expanded={recentsExpanded}
            aria-controls="{scope}-recents-list"
            onclick={() => (recentsExpanded = !recentsExpanded)}
          >
            {#if recentsExpanded}
              <span>Show less</span><ChevronUp class="icon-sm" aria-hidden="true" />
            {:else}
              <span>Show more</span><ChevronDown class="icon-sm" aria-hidden="true" />
            {/if}
          </button>
        {/if}
        {#if atLoadCap}
          <p class="sidebar-cap-hint">Showing the {RECENT_LOAD_LIMIT} most recent chats.</p>
        {/if}
      </SidebarSection>
    {/if}

    {#if app.showArchived && app.archivedConversations.length}
      <section class="sidebar-section" aria-label="Archived conversations">
        <p class="sidebar-label"><span>Archived</span></p>
        <ul class="conversation-list">
          {#each app.archivedConversations as item (item.id)}
            {@render conversationRow(item)}
          {/each}
        </ul>
      </section>
    {/if}

    {#if !app.conversations.length}
      <p class="sidebar-empty-hint">No conversations yet.</p>
    {/if}
  </div>

  <div class="sidebar-footer">
    <div class="profile-menu-anchor">
      <DropdownMenu.Root onOpenChange={(open) => { if (open) void app.refreshCodingWorkspaceStorage(); }}>
        <DropdownMenu.Trigger
          class="profile-trigger"
          onclick={(event: MouseEvent) => { profileTrigger = event.currentTarget as HTMLElement; }}
        >
          <span class="profile-avatar" aria-hidden="true">Y<span class="profile-status-dot" class:ready={app.online}></span></span>
          <span class="profile-copy">
            <span class="profile-name">You</span>
            <span class="profile-meta">{app.online ? 'Connected' : app.booting ? 'Connecting…' : 'Offline'}</span>
          </span>
          <span class="sr-only">Account menu</span>
        </DropdownMenu.Trigger>
        <DropdownMenu.ContentStatic class="menu-content menu-content--static profile-menu">
          <div class="profile-menu-head">
            <span class="profile-avatar profile-avatar--large" aria-hidden="true">{accountInitial}</span>
            <span>
              <strong>{accountName}</strong>
              <small>{accountUsername || 'Personal workspace'}</small>
            </span>
          </div>
          <DropdownMenu.Separator class="menu-separator" />
          <DropdownMenu.Item class="menu-item" onclick={() => { app.closeSidebar(); window.location.hash = '/settings'; }}>
            <Settings class="icon-sm" aria-hidden="true" /> Settings
          </DropdownMenu.Item>
          <DropdownMenu.Item class="menu-item" onclick={() => { app.closeSidebar(); window.location.hash = '/connections'; }}>
            <Cable class="icon-sm" aria-hidden="true" /> Connections
            {#if app.connections.length}<span class="menu-meta">{app.connections.length}</span>{/if}
          </DropdownMenu.Item>
          <DropdownMenu.Item
            class="menu-item"
            onclick={() => {
              app.closeSidebar();
              app.openCodingWorkspaceManager(profileTrigger);
            }}
          >
            <Boxes class="icon-sm" aria-hidden="true" /> Workspaces
            {#if app.codingWorkspaceLiveCount > 0}
              <span class="menu-meta">{app.codingWorkspaceLiveCount}</span>
            {/if}
          </DropdownMenu.Item>
          <DropdownMenu.Separator class="menu-separator" />
          <DropdownMenu.Item
            class="menu-item"
            onclick={() => {
              app.closeSidebar();
              void app.signOut();
            }}
          >
            <LogOut class="icon-sm" aria-hidden="true" /> Sign out
          </DropdownMenu.Item>
        </DropdownMenu.ContentStatic>
      </DropdownMenu.Root>
    </div>
  </div>
</div>
