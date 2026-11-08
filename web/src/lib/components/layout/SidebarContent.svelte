<script lang="ts">
  import { DropdownMenu } from 'bits-ui';
  import {
    Archive,
    ArchiveRestore,
    Cable,
    ChevronDown,
    ChevronUp,
    EyeOff,
    Folder,
    FolderPlus,
    LoaderCircle,
    MessageSquare,
    MoreHorizontal,
    Pencil,
    Pin,
    PinOff,
    Plus,
    Search,
    Settings,
    Trash2
  } from '@lucide/svelte';
  import { app } from '../../app-state.svelte';
  import { formatAbsoluteTimestamp } from '../../format';
  import type { Conversation } from '../../api';
  import Button from '../ui/Button.svelte';

  let folderInputOpen = $state(false);
  let folderName = $state('');

  async function createFolder(event: SubmitEvent) {
    event.preventDefault();
    await app.createFolder(folderName);
    folderName = '';
    folderInputOpen = false;
  }
</script>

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
        {#if item.pinned || item.folder_name || item.archived}
          <span class="conversation-meta">
            {#if item.pinned}<Pin class="icon-sm" aria-label="Pinned" />{/if}
            {#if item.folder_name}<span>{item.folder_name}</span>{/if}
            {#if item.archived}<span>Archived</span>{/if}
          </span>
        {/if}
      </button>
      <DropdownMenu.Root>
        <DropdownMenu.Trigger
          class="btn btn--ghost btn--icon btn--sm conversation-menu"
          aria-label="Actions for {item.title}"
        >
          <MoreHorizontal class="icon-sm" aria-hidden="true" />
        </DropdownMenu.Trigger>
        <DropdownMenu.ContentStatic class="menu-content menu-content--static">
          <DropdownMenu.Item class="menu-item" onclick={() => void app.beginRename(item.id, item.title)}>
            <Pencil class="icon-sm" aria-hidden="true" /> Rename
          </DropdownMenu.Item>
          <DropdownMenu.Item class="menu-item" onclick={() => void app.togglePinnedFor(item.id)}>
            {#if item.pinned}
              <PinOff class="icon-sm" aria-hidden="true" /> Unpin
            {:else}
              <Pin class="icon-sm" aria-hidden="true" /> Pin
            {/if}
          </DropdownMenu.Item>
          <DropdownMenu.Separator class="menu-separator" />
          <DropdownMenu.Group>
            <DropdownMenu.GroupHeading class="menu-label">Move to project</DropdownMenu.GroupHeading>
            <DropdownMenu.Item class="menu-item" onclick={() => void app.moveConversationToFolder(item.id, '')}>
              <Folder class="icon-sm" aria-hidden="true" /> No project
            </DropdownMenu.Item>
            {#each app.folders as folder (folder.id)}
              <DropdownMenu.Item class="menu-item" onclick={() => void app.moveConversationToFolder(item.id, folder.id)}>
                <Folder class="icon-sm" aria-hidden="true" /> {folder.name}
              </DropdownMenu.Item>
            {/each}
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
        </DropdownMenu.ContentStatic>
      </DropdownMenu.Root>
    </div>
  </li>
{/snippet}

<div class="sidebar-content">
  <div class="sidebar-body">
    <div class="sidebar-primary">
      <Button variant="primary" onclick={() => void app.newConversation()}>
        <Plus class="icon" aria-hidden="true" /> New chat
      </Button>
      <DropdownMenu.Root>
        <DropdownMenu.Trigger
          class="btn btn--primary btn--icon sidebar-new-chat-menu"
          aria-label="More new chat options"
          title="More new chat options"
        >
          <ChevronDown class="icon-sm" aria-hidden="true" />
        </DropdownMenu.Trigger>
        <DropdownMenu.ContentStatic class="menu-content menu-content--static">
          <DropdownMenu.Item class="menu-item" onclick={() => void app.newConversation()}>
            <MessageSquare class="icon-sm" aria-hidden="true" /> New chat
          </DropdownMenu.Item>
          <DropdownMenu.Item class="menu-item" onclick={() => void app.startIncognito()}>
            <EyeOff class="icon-sm" aria-hidden="true" /> Incognito chat
          </DropdownMenu.Item>
        </DropdownMenu.ContentStatic>
      </DropdownMenu.Root>
    </div>

    <button class="btn sidebar-search" type="button" onclick={() => app.openSearchDialog()}>
      <Search class="icon" aria-hidden="true" />
      Search chats
    </button>

    <div class="sidebar-section">
      <p class="sidebar-label">
        <span>Projects</span>
        <button type="button" aria-label="Create project" title="Create project" onclick={() => folderInputOpen = !folderInputOpen}>
          <FolderPlus class="icon-sm" aria-hidden="true" />
        </button>
      </p>
      {#if folderInputOpen}
        <form class="inline-actions folder-create-form" onsubmit={createFolder}>
          <input class="input" bind:value={folderName} maxlength="80" placeholder="Project name" aria-label="Project name" required />
          <Button variant="secondary" type="submit">Add</Button>
        </form>
      {/if}
      <div class="folder-list">
        {#if app.folders.length}
          <button class="folder-chip" class:is-active={!app.selectedFolderId} type="button" onclick={() => app.openFolderFilter(null)}>
            All chats
          </button>
        {/if}
        {#each app.folders as folder (folder.id)}
          <button
            class="folder-chip"
            class:is-active={app.selectedFolderId === folder.id}
            type="button"
            onclick={() => app.openFolderFilter(folder.id)}
          >
            {folder.name}
          </button>
        {/each}
      </div>
    </div>

    {#if app.pinnedConversations.length}
      <section class="sidebar-section" aria-label="Pinned conversations">
        <p class="sidebar-label"><span>Pinned</span></p>
        <ul class="conversation-list">
          {#each app.pinnedConversations as item (item.id)}
            {@render conversationRow(item)}
          {/each}
        </ul>
      </section>
    {/if}

    {#each app.recentGroups as group (group.label)}
      <section class="sidebar-section" aria-label={group.label}>
        <p class="sidebar-label"><span>{group.label}</span></p>
        <ul class="conversation-list">
          {#each group.items as item (item.id)}
            {@render conversationRow(item)}
          {/each}
        </ul>
      </section>
    {/each}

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
    <button class="nav-row" type="button" onclick={() => app.toggleShowArchived()}>
      {#if app.showArchived}
        <ArchiveRestore class="icon-sm" aria-hidden="true" /> Hide archive
      {:else}
        <Archive class="icon-sm" aria-hidden="true" /> Show archive
      {/if}
    </button>
    <DropdownMenu.Root>
      <DropdownMenu.Trigger class="profile-trigger">
        <span class="profile-avatar" aria-hidden="true">Y<span class="profile-status-dot" class:ready={app.online}></span></span>
        <span class="profile-copy">
          <span class="profile-name">You</span>
          <span class="profile-meta">{app.online ? 'Connected' : app.booting ? 'Connecting…' : 'Offline'}</span>
        </span>
        <span class="sr-only">Account menu</span>
        <ChevronUp class="icon-sm profile-chevron" aria-hidden="true" />
      </DropdownMenu.Trigger>
      <DropdownMenu.ContentStatic class="menu-content menu-content--static profile-menu">
        <div class="profile-menu-head">
          <span class="profile-avatar profile-avatar--large" aria-hidden="true">Y</span>
          <span>
            <strong>You</strong>
            <small>Personal workspace</small>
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
      </DropdownMenu.ContentStatic>
    </DropdownMenu.Root>
  </div>
</div>
