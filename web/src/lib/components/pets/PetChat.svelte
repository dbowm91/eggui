<script lang="ts">
  import type { BotRecord, ConversationMessage } from '../../api';

  let {
    bot,
    messages,
    loading
  }: {
    bot: BotRecord;
    messages: ConversationMessage[];
    loading: boolean;
  } = $props();

  /** How long the scrollbar stays bright after the owner scrolls. */
  const SCROLL_HINT_MS = 900;

  let scrolling = $state(false);
  let scroller = $state<HTMLDivElement | null>(null);
  let scrollTimer: ReturnType<typeof setTimeout> | undefined;

  /**
   * The window shows the end of the conversation.
   *
   * The scroll happens after the new turns are in the DOM, so the owner
   * lands on the newest message rather than on the top of the list.
   */
  $effect(() => {
    messages;
    loading;
    queueMicrotask(() => {
      if (scroller) scroller.scrollTop = scroller.scrollHeight;
    });
  });

  /** The scrollbar is bright while the owner scrolls, and then it gets out of the way. */
  function onScroll() {
    scrolling = true;
    if (scrollTimer) clearTimeout(scrollTimer);
    scrollTimer = setTimeout(() => (scrolling = false), SCROLL_HINT_MS);
  }
</script>

<div
  class="pet-chat-scroll"
  class:is-scrolling={scrolling}
  bind:this={scroller}
  onscroll={onScroll}
  role="log"
  aria-label="{bot.name}'s chat"
>
  <div class="pet-chat-list">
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
</div>
