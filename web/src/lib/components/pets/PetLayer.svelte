<script lang="ts">
  import { latestConversationMessage } from '../../api';
  import { app } from '../../app-state.svelte';
  import { botsState } from '../../bots-state.svelte';
  import { petState, PET_POLL_MS } from '../../pets/pet-state.svelte';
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
</script>

<div class="pet-layer">
  {#each expanded as bot (bot.id)}
    <Pet {bot} />
  {/each}
</div>
