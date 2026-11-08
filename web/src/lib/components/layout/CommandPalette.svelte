<script lang="ts">
  import { Dialog } from 'bits-ui';
  import { Cable, EyeOff, MessageSquare, Plus, Search, Settings, SunMoon } from '@lucide/svelte';
  import { app } from '../../app-state.svelte';
  import { theme } from '../../theme.svelte';
  import { withoutStyle } from '../ui/props';

  type CommandEntry = {
    key: string;
    label: string;
    keywords: string;
    context?: string;
    icon: typeof Plus;
    action: () => void;
  };

  let query = $state('');
  let activeIndex = $state(0);
  let inputEl = $state<HTMLInputElement | undefined>(undefined);

  const actions = $derived<CommandEntry[]>([
    {
      key: 'new-chat',
      label: 'New chat',
      keywords: 'new chat conversation',
      icon: Plus,
      action: () => void app.newConversation()
    },
    {
      key: 'incognito-chat',
      label: 'Incognito chat',
      keywords: 'incognito private ephemeral not saved no history',
      icon: EyeOff,
      action: () => void app.startIncognito()
    },
    {
      key: 'search',
      label: 'Search messages',
      keywords: 'search messages history',
      icon: Search,
      action: () => app.openSearchDialog()
    },
    {
      key: 'connections',
      label: 'Connections',
      keywords: 'connections provider model',
      context: String(app.connections.length),
      icon: Cable,
      action: () => { window.location.hash = '/connections'; }
    },
    {
      key: 'settings',
      label: 'Settings',
      keywords: 'settings appearance data',
      icon: Settings,
      action: () => { window.location.hash = '/settings'; }
    },
    {
      key: 'theme',
      label: 'Cycle theme',
      keywords: 'appearance theme cyber red green blue dark light',
      context: theme.label,
      icon: SunMoon,
      action: () => theme.cycle()
    }
  ]);

  const conversationEntries = $derived<CommandEntry[]>(
    app.conversations.map(conversation => ({
      key: `conversation-${conversation.id}`,
      label: conversation.title,
      keywords: `${conversation.title} ${conversation.folder_name ?? ''}`,
      context: conversation.pinned ? 'Pinned' : conversation.folder_name ?? '',
      icon: MessageSquare,
      action: () => app.openConversation(conversation.id)
    }))
  );

  const filteredActions = $derived(filter(actions));
  const filteredConversations = $derived(filter(conversationEntries));
  const flat = $derived([...filteredActions, ...filteredConversations]);

  function filter(items: CommandEntry[]): CommandEntry[] {
    const needle = query.trim().toLowerCase();
    if (!needle) return items;
    return items.filter(item => `${item.label} ${item.keywords}`.toLowerCase().includes(needle));
  }

  function run(entry: CommandEntry) {
    app.commandOpen = false;
    entry.action();
  }

  function keydown(event: KeyboardEvent) {
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      activeIndex = Math.min(activeIndex + 1, Math.max(flat.length - 1, 0));
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      activeIndex = Math.max(activeIndex - 1, 0);
    } else if (event.key === 'Enter' && flat[activeIndex]) {
      event.preventDefault();
      run(flat[activeIndex]);
    }
  }

  $effect(() => {
    if (app.commandOpen) {
      query = '';
      activeIndex = 0;
      requestAnimationFrame(() => inputEl?.focus());
    }
  });
</script>

<Dialog.Root bind:open={app.commandOpen} onOpenChange={(open) => { if (!open) app.closeCommand(); }}>
  <Dialog.Overlay>
    {#snippet child({ props })}
      {@const overlayProps = withoutStyle(props)}
      <div {...overlayProps} class="dialog-overlay"></div>
    {/snippet}
  </Dialog.Overlay>
  <Dialog.Content preventScroll={false}>
    {#snippet child({ props })}
      {@const contentProps = withoutStyle(props)}
      <div {...contentProps} class="dialog-content command-dialog">
        <Dialog.Title class="sr-only">Command palette</Dialog.Title>
        <Dialog.Description class="sr-only">Search conversations and run common actions.</Dialog.Description>
        <div class="command-root">
          <label class="sr-only" for="command-input">Search conversations and actions</label>
          <input
            id="command-input"
            class="command-input"
            bind:this={inputEl}
            bind:value={query}
            oninput={() => (activeIndex = 0)}
            onkeydown={keydown}
            role="combobox"
            aria-autocomplete="list"
            aria-expanded="true"
            aria-controls="command-options"
            aria-activedescendant={flat[activeIndex] ? `command-option-${activeIndex}` : undefined}
            placeholder="Search conversations and actions…"
          />
          <div class="command-list" id="command-options" role="listbox" aria-label="Commands and conversations">
            {#if filteredActions.length}
              <p class="command-group-heading">Actions</p>
              {#each filteredActions as entry (entry.key)}
                {@const index = flat.indexOf(entry)}
                <button
                  id="command-option-{index}"
                  class="command-item"
                  type="button"
                  role="option"
                  aria-selected={activeIndex === index}
                  onclick={() => run(entry)}
                >
                  <entry.icon class="icon" aria-hidden="true" />
                  <span>{entry.label}</span>
                  {#if entry.context}<span class="command-context">{entry.context}</span>{/if}
                </button>
              {/each}
            {/if}
            {#if filteredConversations.length}
              <p class="command-group-heading">Conversations</p>
              {#each filteredConversations as entry (entry.key)}
                {@const index = flat.indexOf(entry)}
                <button
                  id="command-option-{index}"
                  class="command-item"
                  type="button"
                  role="option"
                  aria-selected={activeIndex === index}
                  onclick={() => run(entry)}
                >
                  <entry.icon class="icon" aria-hidden="true" />
                  <span>{entry.label}</span>
                  {#if entry.context}<span class="command-context">{entry.context}</span>{/if}
                </button>
              {/each}
            {/if}
            {#if !flat.length}
              <p class="command-empty">No matches found.</p>
            {/if}
          </div>
        </div>
      </div>
    {/snippet}
  </Dialog.Content>
</Dialog.Root>
