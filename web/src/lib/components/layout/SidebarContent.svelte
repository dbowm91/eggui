<script lang="ts">
  import { DropdownMenu } from 'bits-ui';
  import {
    Archive,
    ArchiveRestore,
    Cable,
    Folder,
    FolderPlus,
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
  import { router } from '../../router.svelte';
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
  <li>
    <div class="conversation-row" class:is-selected={app.selectedConversationId === item.id}>
      <button
        class="conversation-link"
        type="button"
        data-conversation-id={item.id}
        aria-current={app.selectedConversationId === item.id ? 'page' : undefined}
        onclick={() => app.openConversation(item.id)}
      >
        <span class="conversation-title">{item.title}</span>
        <span class="conversation-meta">
          {#if item.pinned}<Pin class="icon-sm" aria-label="Pinned" />{/if}
          {#if item.folder_name}<span>{item.folder_name}</span>{/if}
          {#if item.archived}<span>Archived</span>{/if}
          <span>{item.updated_at_ms ? new Date(item.updated_at_ms).toLocaleDateString(undefined, { month: 'short', day: 'numeric' }) : ''}</span>
        </span>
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
            <DropdownMenu.GroupHeading class="menu-label">Move to folder</DropdownMenu.GroupHeading>
            <DropdownMenu.Item class="menu-item" onclick={() => void app.moveConversationToFolder(item.id, '')}>
              <Folder class="icon-sm" aria-hidden="true" /> No folder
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
  <div class="sidebar-head">
    <a href="#/chat" class="sidebar-brand" onclick={() => app.closeSidebar()}>
      <span class="brand-mark">e</span>
      <span>EGGUI</span>
    </a>
    <span class="badge" class:badge--success={app.online}>{app.online ? 'Local' : 'Offline'}</span>
  </div>

  <div class="sidebar-body">
    <div class="sidebar-primary">
      <Button variant="primary" onclick={() => void app.newConversation()}>
        <Plus class="icon" aria-hidden="true" /> New chat
      </Button>
      <Button variant="secondary" size="icon" label="Command palette" title="Command palette" onclick={() => app.openCommand()}>
        <Search class="icon" aria-hidden="true" />
      </Button>
    </div>

    <button class="btn sidebar-search" type="button" onclick={() => app.openSearchDialog()}>
      <Search class="icon" aria-hidden="true" />
      Search chats
      <kbd class="kbd">⌘K</kbd>
    </button>

    <div class="sidebar-section">
      <p class="sidebar-label">
        <span>Folders</span>
        <button type="button" aria-label="Create folder" title="Create folder" onclick={() => folderInputOpen = !folderInputOpen}>
          <FolderPlus class="icon-sm" aria-hidden="true" />
        </button>
      </p>
      {#if folderInputOpen}
        <form class="inline-actions folder-create-form" onsubmit={createFolder}>
          <input class="input" bind:value={folderName} maxlength="80" placeholder="Folder name" aria-label="Folder name" required />
          <Button variant="secondary" type="submit">Add</Button>
        </form>
      {/if}
      <div class="folder-list">
        <button class="folder-chip" class:is-active={!app.selectedFolderId} type="button" onclick={() => app.openFolderFilter(null)}>
          All chats
        </button>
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
      <div class="empty-state sidebar-empty">
        <p>No conversations yet.</p>
        <Button variant="secondary" size="sm" onclick={() => void app.newConversation()}>Start a chat</Button>
      </div>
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
    <a href="#/connections" class="nav-row" class:is-current={router.route.name === 'connections'} aria-current={router.route.name === 'connections' ? 'page' : undefined} onclick={() => app.closeSidebar()}>
      <Cable class="icon-sm" aria-hidden="true" /> Connections
    </a>
    <a href="#/settings" class="nav-row" class:is-current={router.route.name === 'settings'} aria-current={router.route.name === 'settings' ? 'page' : undefined} onclick={() => app.closeSidebar()}>
      <Settings class="icon-sm" aria-hidden="true" /> Settings
    </a>
    <div class="sidebar-footer-row">
      <span class="topbar-status">
        <span class="status-dot" class:ready={app.online}></span>
        {app.online ? 'Local server connected' : 'Connecting…'}
      </span>
    </div>
  </div>
</div>
