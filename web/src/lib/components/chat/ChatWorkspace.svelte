<script lang="ts">
  import { DropdownMenu } from 'bits-ui';
  import { Archive, ArchiveRestore, BookOpen, EyeOff, Globe2, Info, Layers, MoreHorizontal, Pencil, Pin, PinOff, Trash2 } from '@lucide/svelte';
  import { app } from '../../app-state.svelte';
  import { memoryModeExplanations, memoryModeLabels } from '../../memory';
  import Button from '../ui/Button.svelte';
  import Composer from './Composer.svelte';
  import ContextPanel from './ContextPanel.svelte';
  import MessageList from './MessageList.svelte';

  const projectFolder = $derived(app.currentFolder);
  // Bots M008: the Context inspector exists only for a bot's one conversation.
  const botConversation = $derived(app.botForConversation(app.selectedConversationId));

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

  const messageCount = $derived(app.visibleMessages.length);
  const branchCount = $derived(app.conversationDetail?.branches.length ?? 0);
  const conversationMemoryOn = $derived(app.currentConversation?.memory_enabled !== false);
  let dragDepth = $state(0);
  const dropActive = $derived(dragDepth > 0);

  function hasFiles(event: DragEvent): boolean {
    return Array.from(event.dataTransfer?.types ?? []).includes('Files');
  }

  function dragEnter(event: DragEvent) {
    if (!hasFiles(event)) return;
    event.preventDefault();
    dragDepth += 1;
  }

  function dragOver(event: DragEvent) {
    if (hasFiles(event)) event.preventDefault();
  }

  function dragLeave(event: DragEvent) {
    if (!hasFiles(event)) return;
    dragDepth = Math.max(0, dragDepth - 1);
  }

  function drop(event: DragEvent) {
    if (!hasFiles(event)) return;
    event.preventDefault();
    dragDepth = 0;
    if (event.dataTransfer?.files.length) void app.uploadFiles(event.dataTransfer.files);
  }

  $effect(() => {
    // Keep a drop outside the chat panel from navigating the whole tab away.
    const prevent = (event: DragEvent) => {
      if (hasFiles(event)) event.preventDefault();
    };
    window.addEventListener('dragover', prevent);
    window.addEventListener('drop', prevent);
    return () => {
      window.removeEventListener('dragover', prevent);
      window.removeEventListener('drop', prevent);
    };
  });
</script>

<div
  class="chat-workspace"
  class:is-drop-target={dropActive}
  role="region"
  aria-label="Chat workspace"
  ondragenter={dragEnter}
  ondragover={dragOver}
  ondragleave={dragLeave}
  ondrop={drop}
>
  {#if dropActive}
    <div class="chat-drop-overlay" role="status">
      <strong>Drop to attach</strong>
      <span>Files are stored locally and sent with your next message.</span>
    </div>
  {/if}
  <div class="chat-shell" class:has-context={Boolean(app.selectedConversationId && app.contextPanel)}>
    <section class="chat-panel" aria-labelledby={app.selectedConversationId ? 'conversation-title' : undefined}>
      {#if app.selectedConversationId}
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
                  <DropdownMenu.Portal>
                    <DropdownMenu.Content class="menu-content" sideOffset={6} align="end">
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
                      {#if !botConversation}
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
                      {/if}
                    </DropdownMenu.Content>
                  </DropdownMenu.Portal>
                </DropdownMenu.Root>
              </div>
            {/if}
            <div class="chat-subtitle">
              <span>{messageCount} message{messageCount === 1 ? '' : 's'}</span>
              {#if app.selectedConnection?.name}<span>·</span><span>{app.selectedConnection.name}</span>{/if}
              {#if app.selectedModelId}<span>·</span><span>{app.selectedModelId}</span>{/if}
              {#if projectFolder}
                <span>·</span>
                <span class="memory-mode-indicator">
                  <span class="badge" title={memoryModeExplanations[projectFolder.memory_mode]}>
                    Memory: {memoryModeLabels[projectFolder.memory_mode]}
                  </span>
                </span>
              {/if}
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
            <button
              class="incognito-toggle"
              type="button"
              aria-label="Incognito"
              aria-pressed={!conversationMemoryOn}
              title={conversationMemoryOn
                ? 'Turn on incognito: memory is off for this chat; tools, attachments, and deep research keep working.'
                : 'Turn off incognito: future runs may use memory again.'}
              disabled={app.isGenerating || app.memoryToggleBusy}
              onclick={() => void app.setConversationMemoryEnabled(!conversationMemoryOn)}
            >
              <EyeOff class="icon-sm" aria-hidden="true" />
              <span>{app.memoryToggleBusy ? 'Saving…' : 'Incognito'}</span>
            </button>
            <Button
              variant="ghost"
              size="sm"
              label="Instructions"
              title="Conversation instructions"
              class="context-toggle {app.contextPanel === 'instructions' ? 'is-active' : ''}"
              onclick={() => app.toggleContextPanel('instructions')}
            >
              <BookOpen class="icon-sm" aria-hidden="true" /><span class="context-label">Instructions</span>
            </Button>
            {#if !botConversation}
              <Button
                variant="ghost"
                size="sm"
                label={app.webEvidence.length ? `Sources ${app.webEvidence.length}` : 'Sources'}
                title="Web sources"
                class="context-toggle {app.contextPanel === 'sources' ? 'is-active' : ''}"
                onclick={() => app.toggleContextPanel('sources')}
              >
                <Globe2 class="icon-sm" aria-hidden="true" /><span class="context-label">Sources</span>
                {#if app.webEvidence.length}<span class="badge">{app.webEvidence.length}</span>{/if}
              </Button>
            {/if}
            <Button
              variant="ghost"
              size="sm"
              label="Details"
              title="Conversation details"
              class="context-toggle {app.contextPanel === 'details' ? 'is-active' : ''}"
              onclick={() => app.toggleContextPanel('details')}
            >
              <Info class="icon-sm" aria-hidden="true" /><span class="context-label">Details</span>
            </Button>
            {#if botConversation}
              <Button
                variant="ghost"
                size="sm"
                label="Bot context"
                title="The context the bot is given"
                class="context-toggle {app.contextPanel === 'bot-context' ? 'is-active' : ''}"
                onclick={() => app.toggleContextPanel('bot-context')}
              >
                <Layers class="icon-sm" aria-hidden="true" /><span class="context-label">Context</span>
              </Button>
            {/if}
          </div>
        </header>
      {/if}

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
          {#if !app.selectedConversationId && app.draftFolder}
            <p class="draft-project-hint">
              New chat in <strong>{app.draftFolder.name}</strong>
            </p>
          {/if}
          <Composer />
        </div>
      </div>
      <p class="sr-only" role="status" aria-live="polite">{liveStatus}</p>
    </section>

    {#if app.selectedConversationId && app.contextPanel}
      <ContextPanel />
    {/if}
  </div>
</div>
