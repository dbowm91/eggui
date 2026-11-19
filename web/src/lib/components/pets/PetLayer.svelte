<script lang="ts">
  import { onMount } from 'svelte';
  import { latestConversationMessage, latestRun } from '../../api';
  import { app } from '../../app-state.svelte';
  import { botsState } from '../../bots-state.svelte';
  import { petLibrary } from '../../pets/pet-library.svelte';
  import { petState, PET_BUSY_POLL_MS, PET_POLL_MS } from '../../pets/pet-state.svelte';
  import Pet from './Pet.svelte';

  // Only the bots the owner opened a pet for are on screen.
  const expanded = $derived(botsState.bots.filter(bot => petState.binding(bot.id).expanded));

  let polling = false;

  /**
   * Ask each visible bot for the newest thing it said.
   *
   * The first answer is the baseline rather than news: a pet that was closed
   * while the bot talked does not replay old messages, and the next thing the
   * bot says is what raises a bubble.
   */
  async function poll(): Promise<void> {
    if (polling) return;
    if (typeof document !== 'undefined' && document.hidden) return;
    polling = true;
    try {
      for (const bot of botsState.bots) {
        if (!petState.binding(bot.id).expanded) continue;
        // Is the bot working? The pet says so while the owner is elsewhere,
        // so the owner does not have to open the chat to find out.
        const run = await latestRun(bot.conversation_id).catch(() => null);
        petState.setWorking(
          bot.id,
          run?.status === 'queued' || run?.status === 'streaming'
        );
        const message = await latestConversationMessage(bot.conversation_id).catch(() => null);
        if (!message) {
          if (!petState.isWatching(bot.id)) petState.beginWatching(bot.id);
          continue;
        }
        const seen = petState.seenMessage(bot.id);
        if (seen === message.id) continue;
        if (!petState.isWatching(bot.id)) {
          petState.beginWatching(bot.id);
          petState.noteMessage(bot.id, message.id);
          continue;
        }
        petState.showBubble(bot.id, message.id, message.text);
        // A message the owner is already reading is not a notification: the
        // bell counts what was said while the owner was elsewhere.
        if (app.selectedConversationId !== bot.conversation_id) {
          petState.pushAlert(bot.id, message.id, message.text, message.created_at_ms);
        }
      }
    } finally {
      polling = false;
    }
  }

  // The pets the owner brought live on the server, so they are read once
  // when the app starts rather than every time a pet is opened.
  onMount(() => {
    void petLibrary.load();
  });

  $effect(() => {
    const ids = expanded.map(bot => bot.id).join(',');
    if (!ids) return;
    const timer = setInterval(() => void poll(), PET_POLL_MS);
    void poll();
    return () => clearInterval(timer);
  });

  // A workspace change may mean the bot just spoke, so look now rather than
  // at the next poll.
  $effect(() => {
    petState.workspaceTick;
    void poll();
  });

  // While a bot is working the pet looks more often. The owner is waiting
  // for the answer, and the pet is the one that says it is on its way.
  $effect(() => {
    const busy = expanded.some(bot => petState.isWorking(bot.id));
    if (!busy) return;
    const timer = setInterval(() => void poll(), PET_BUSY_POLL_MS);
    return () => clearInterval(timer);
  });
</script>

<div class="pet-layer">
  {#each expanded as bot (bot.id)}
    <Pet {bot} />
  {/each}
</div>
