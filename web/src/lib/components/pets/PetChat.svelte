<script lang="ts">
  import { ArrowDown } from '@lucide/svelte';
  import type { BotRecord, ConversationMessage } from '../../api';
  import { app } from '../../app-state.svelte';

  let {
    bot,
    messages,
    loading,
    working,
    failed,
    onretry
  }: {
    bot: BotRecord;
    messages: ConversationMessage[];
    loading: boolean;
    /** True while the bot's conversation has a run in flight. */
    working: boolean;
    /** True when the last attempt to load the turns failed. */
    failed: boolean;
    /** Ask for the turns again. */
    onretry?: () => void;
  } = $props();

  /** How long the scrollbar stays bright after the owner scrolls. */
  const SCROLL_HINT_MS = 900;

  let scrolling = $state(false);
  let scroller = $state<HTMLDivElement | null>(null);
  let scrollTimer: ReturnType<typeof setTimeout> | undefined;

  /**
   * Whether the window follows the conversation.
   *
   * It follows while the owner is at the end of it, and stops as soon as
   * they scroll up: a scroll up is a reading position, and a turn that
   * arrives then must not take the window away from them.
   */
  let following = $state(true);
  /** The last place the owner was at, so a scroll up can be told apart. */
  let lastScrollTop = 0;
  /** The turns that arrived while the owner was reading further up. */
  let waiting = $state(0);
  /** How many turns the window showed the last time it looked. */
  let shown = 0;

  $effect(() => {
    messages;
    loading;
    queueMicrotask(() => {
      if (!scroller) return;
      // The scroll happens after the new turns are in the DOM, so the owner
      // lands on the newest message rather than on the top of the list.
      if (following) {
        scroller.scrollTop = scroller.scrollHeight;
        waiting = 0;
        shown = messages.length;
        return;
      }
      // The owner is reading further up, so the new turn waits at the end
      // of the conversation and the window says so. A turn that arrives
      // out of sight must never look like a turn that never came.
      waiting += Math.max(0, messages.length - shown);
      shown = messages.length;
    });
  });

  /** Take the owner to the turns that are waiting at the end. */
  function jumpToEnd() {
    following = true;
    waiting = 0;
    if (scroller) scroller.scrollTop = scroller.scrollHeight;
  }

  /** The scrollbar is bright while the owner scrolls, and then it gets out of the way. */
  function onScroll() {
    const element = scroller;
    if (element) {
      const distance = element.scrollHeight - element.scrollTop - element.clientHeight;
      // Scrolling up is the owner reading: the window stops following the
      // conversation there. Scrolling back to the end starts it again.
      if (element.scrollTop < lastScrollTop) following = false;
      else if (distance < 24) following = true;
      lastScrollTop = element.scrollTop;
    }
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
    {:else if failed && !messages.length}
      <p class="pet-chat-note pet-chat-note--error">
        The turns could not be loaded. The server may be an older build.
      </p>
      {#if onretry}
        <button class="pet-chat-retry" type="button" onclick={onretry}>Try again</button>
      {/if}
    {:else}
      {#each messages as message (message.id)}
        <div class="pet-chat-row pet-chat-row--{message.role}">
          <div class="pet-chat-bubble">{@html app.renderMessage(message.text)}</div>
        </div>
      {/each}
    {/if}
    {#if working}
      <div class="pet-chat-row pet-chat-row--assistant">
        <div class="pet-chat-bubble pet-chat-thinking" role="status" aria-label="{bot.name} is working">
          <span></span><span></span><span></span>
        </div>
      </div>
    {/if}
  </div>
</div>

{#if waiting > 0}
  <button class="pet-chat-new" type="button" onclick={jumpToEnd} aria-label="Show the new turns">
    <ArrowDown class="icon-sm" aria-hidden="true" />
    {waiting}
  </button>
{/if}
