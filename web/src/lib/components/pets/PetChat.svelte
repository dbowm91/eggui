<script lang="ts">
  import { ArrowUp } from '@lucide/svelte';
  import { conversationMessages, type BotRecord, type ConversationMessage } from '../../api';
  import { app } from '../../app-state.svelte';
  import { petState } from '../../pets/pet-state.svelte';

  let { bot }: { bot: BotRecord } = $props();

  /** How many turns the window shows. A window is a glance, not an archive. */
  const WINDOW_MESSAGES = 40;
  /** How long the scrollbar stays visible after the owner scrolls. */
  const SCROLL_HINT_MS = 900;

  let messages = $state<ConversationMessage[]>([]);
  let draft = $state('');
  let loading = $state(true);
  let scrolling = $state(false);
  let scroller = $state<HTMLDivElement | null>(null);
  let scrollTimer: ReturnType<typeof setTimeout> | undefined;
  let pending = 0;

  async function load() {
    const loaded = await conversationMessages(bot.conversation_id, WINDOW_MESSAGES).catch(
      () => [] as ConversationMessage[]
    );
    messages = loaded;
    loading = false;
    scrollToEnd();
  }

  // The pet already knows when the bot spoke, so the window refreshes then
  // rather than asking the server on a timer of its own.
  $effect(() => {
    petState.messageTick;
    void load();
  });

  function scrollToEnd() {
    queueMicrotask(() => {
      if (scroller) scroller.scrollTop = scroller.scrollHeight;
    });
  }

  /** The scrollbar is there while the owner scrolls, and then it gets out of the way. */
  function onScroll() {
    scrolling = true;
    if (scrollTimer) clearTimeout(scrollTimer);
    scrollTimer = setTimeout(() => (scrolling = false), SCROLL_HINT_MS);
  }

  async function send() {
    const text = draft.trim();
    if (!text) return;
    const sent = await petState.send(bot, text, {
      connectionId: app.selectedConnectionId,
      modelId: app.selectedModelId
    });
    if (!sent) return;
    draft = '';
    pending += 1;
    messages = [
      ...messages,
      { id: `pending-${pending}`, role: 'user', text, created_at_ms: Date.now() }
    ];
    scrollToEnd();
  }
</script>

<div class="pet-window pet-chat">
  <div
    class="pet-chat-scroll"
    class:is-scrolling={scrolling}
    bind:this={scroller}
    onscroll={onScroll}
    role="log"
    aria-label="{bot.name}'s chat"
  >
    {#if loading}
      <p class="pet-chat-note">Loading…</p>
    {:else if !messages.length}
      <p class="pet-chat-note">Nothing here yet.</p>
    {:else}
      {#each messages as message (message.id)}
        <div class="pet-chat-row pet-chat-row--{message.role}">
          <div class="pet-chat-bubble">{message.text}</div>
        </div>
      {/each}
    {/if}
  </div>

  <form
    class="pet-chat-composer"
    onsubmit={(event: SubmitEvent) => {
      event.preventDefault();
      void send();
    }}
  >
    <input
      class="input pet-chat-input"
      bind:value={draft}
      maxlength="2000"
      placeholder="Message {bot.name}"
      aria-label="Message {bot.name}"
    />
    <button class="btn btn--primary btn--sm pet-chat-send" type="submit" aria-label="Send message">
      <ArrowUp class="icon-sm" aria-hidden="true" />
    </button>
  </form>
</div>
