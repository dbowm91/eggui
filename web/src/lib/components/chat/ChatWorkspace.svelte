<script lang="ts">
  import { DropdownMenu } from 'bits-ui';
  import { Archive, ArchiveRestore, BookOpen, Globe2, Info, MoreHorizontal, Pencil, Pin, PinOff, Plus, Trash2 } from '@lucide/svelte';
  import { app } from '../../app-state.svelte';
  import Button from '../ui/Button.svelte';
  import Composer from './Composer.svelte';
  import ContextPanel from './ContextPanel.svelte';
  import MessageList from './MessageList.svelte';

  const liveStatus = $derived(
    app.isGenerating
      ? 'A response is generating.'
      : app.activeRun?.status === 'completed'
        ? 'Response complete.'
        : app.activeRun?.status === 'failed'
          ? 'Response failed.'
          : app.activeRun?.status === 'cancelled'
            ? 'Response stopped.'
            : ''
  );

  const messageCount = $derived(app.conversationDetail?.messages.length ?? 0);
  const branchCount = $derived(app.conversationDetail?.branches.length ?? 0);
</script>

<div class="chat-workspace" role="region" aria-label="Chat workspace">
{#if !app.selectedConversationId}
  <div class="chat-welcome">
    <div class="chat-welcome-inner">
      <p class="eyebrow">Local workspace</p>
      <h1>Start a chat</h1>
      {#if !app.connections.length}
        <p>Connect a local or OpenAI-compatible model before sending your first message. Your provider key stays on this machine.</p>
        <Button variant="primary" onclick={() => { window.location.hash = '/connections'; }}>
          <Plus class="icon" aria-hidden="true" /> Open connections
        </Button>
      {:else}
        <p>Start a new conversation, or choose one from your history. Pick a model in the composer when you are ready.</p>
        <Button variant="primary" onclick={() => void app.newConversation()}>
          <Plus class="icon" aria-hidden="true" /> New chat
        </Button>
      {/if}
    </div>
  </div>
{:else}
  <div class="chat-shell" class:has-context={app.contextPanel}>
    <section class="chat-panel" aria-labelledby="conversation-title">
      <header class="chat-header">
        <div class="chat-header-main">
          {#if app.editingTitle}
            <form class="title-form" onsubmit={(event) => void app.saveTitle(event)}>
              <label class="sr-only" for="conversation-title-input">Conversation title</label>
              <input id="conversation-title-input" class="input" bind:value={app.titleDraft} maxlength="160" required />
              <Button variant="primary" size="sm" type="submit">Save</Button>
              <Button variant="ghost" size="sm" onclick={() => (app.editingTitle = false)}>Cancel</Button>
            </form>
          {:else}
            <div class="chat-title-row">
              <h1 id="conversation-title">{app.currentConversation?.title ?? 'Loading…'}</h1>
              {#if app.currentConversation?.pinned}<Pin class="icon-sm" aria-label="Pinned" />{/if}
              <DropdownMenu.Root>
                <DropdownMenu.Trigger class="btn btn--ghost btn--icon btn--sm" aria-label="Conversation actions">
                  <MoreHorizontal class="icon-sm" aria-hidden="true" />
                </DropdownMenu.Trigger>
                <DropdownMenu.ContentStatic class="menu-content menu-content--static">
                    <DropdownMenu.Item class="menu-item" onclick={() => app.startEditingTitle()}>
                      <Pencil class="icon-sm" aria-hidden="true" /> Rename
                    </DropdownMenu.Item>
                    <DropdownMenu.Item class="menu-item" onclick={() => void app.togglePinned()}>
                      {#if app.currentConversation?.pinned}
                        <PinOff class="icon-sm" aria-hidden="true" /> Unpin
                      {:else}
                        <Pin class="icon-sm" aria-hidden="true" /> Pin
                      {/if}
                    </DropdownMenu.Item>
                    <DropdownMenu.Item class="menu-item" onclick={() => void app.toggleArchived()}>
                      {#if app.currentConversation?.archived}
                        <ArchiveRestore class="icon-sm" aria-hidden="true" /> Restore
                      {:else}
                        <Archive class="icon-sm" aria-hidden="true" /> Archive
                      {/if}
                    </DropdownMenu.Item>
                    <DropdownMenu.Separator class="menu-separator" />
                    <DropdownMenu.Item
                      class="menu-item menu-item--danger"
                      onclick={() => {
                        const conversation = app.currentConversation;
                        if (conversation) void app.deleteConversation(conversation.id, conversation.title);
                      }}
                    >
                      <Trash2 class="icon-sm" aria-hidden="true" /> Delete
                    </DropdownMenu.Item>
                </DropdownMenu.ContentStatic>
              </DropdownMenu.Root>
            </div>
          {/if}
          <div class="chat-subtitle">
            <span>{messageCount} message{messageCount === 1 ? '' : 's'}</span>
            {#if app.selectedConnection?.name}<span>·</span><span>{app.selectedConnection.name}</span>{/if}
            {#if app.selectedModelId}<span>·</span><span>{app.selectedModelId}</span>{/if}
            {#if branchCount > 1}
              <label class="branch-select">
                <span>Version</span>
                <select
                  class="select"
                  aria-label="Conversation version"
                  value={app.conversationDetail?.conversation.selected_branch_id}
                  onchange={(event) => void app.changeBranch(event)}
                >
                  {#each app.conversationDetail?.branches ?? [] as branch (branch.id)}
                    <option value={branch.id}>{branch.name}</option>
                  {/each}
                </select>
              </label>
            {/if}
          </div>
        </div>
        <div class="chat-actions">
          <Button
            variant="ghost"
            size="sm"
            class="context-toggle {app.contextPanel === 'instructions' ? 'is-active' : ''}"
            onclick={() => app.toggleContextPanel('instructions')}
          >
            <BookOpen class="icon-sm" aria-hidden="true" /> Instructions
          </Button>
          <Button
            variant="ghost"
            size="sm"
            class="context-toggle {app.contextPanel === 'sources' ? 'is-active' : ''}"
            onclick={() => app.toggleContextPanel('sources')}
          >
            <Globe2 class="icon-sm" aria-hidden="true" /> Sources
            {#if app.webEvidence.length}<span class="badge">{app.webEvidence.length}</span>{/if}
          </Button>
          <Button
            variant="ghost"
            size="sm"
            class="context-toggle {app.contextPanel === 'details' ? 'is-active' : ''}"
            onclick={() => app.toggleContextPanel('details')}
          >
            <Info class="icon-sm" aria-hidden="true" /> Details
          </Button>
        </div>
      </header>

      <div class="chat-messages-wrap">
        <MessageList />
        {#if app.showJumpToLatest}
          <button class="btn btn--secondary btn--sm jump-latest" type="button" onclick={() => app.scrollToLatest()}>
            Jump to latest
          </button>
        {/if}
      </div>

      <div class="chat-footer">
        <div class="chat-footer-inner">
          <Composer />
        </div>
      </div>
      <p class="sr-only" role="status" aria-live="polite">{liveStatus}</p>
    </section>

    {#if app.contextPanel}
      <ContextPanel />
    {/if}
  </div>
{/if}
</div>
