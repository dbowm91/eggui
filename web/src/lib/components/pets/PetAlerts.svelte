<script lang="ts">
  import type { BotRecord } from '../../api';
  import { app } from '../../app-state.svelte';
  import { petState, type PetAlert } from '../../pets/pet-state.svelte';

  let {
    bot,
    alerts,
    expanded,
    onexpand
  }: {
    bot: BotRecord;
    alerts: PetAlert[];
    expanded: boolean;
    onexpand: () => void;
  } = $props();

  /** The newest waiting message: the one the stack shows on top. */
  const newest = $derived(alerts[alerts.length - 1]);

  /** The stack says how much is waiting, in the words a reader expects. */
  const stackLabel = $derived(
    `Show ${alerts.length} ${alerts.length === 1 ? 'alert' : 'alerts'} from ${bot.name}`
  );

  /**
   * One alert opens the message it is about: the owner reads it where the
   * bot said it, and it stops waiting.
   */
  function open(alert: PetAlert) {
    app.openMessage(bot.conversation_id, alert.messageId);
    petState.dismissAlert(bot.id, alert.messageId);
  }
</script>

<div class="pet-window pet-alerts">
  {#if !expanded}
    <button
      class="pet-alert-stack"
      type="button"
      aria-expanded="false"
      aria-label={stackLabel}
      onclick={onexpand}
    >
      <span class="pet-alert pet-alert--top">
        <span class="pet-alert-title">{bot.name}</span>
        <span class="pet-alert-text">{newest?.text ?? 'Nothing new.'}</span>
      </span>
    </button>
  {:else}
    <div class="pet-alert-list">
      {#each alerts as alert (alert.messageId)}
        <button
          class="pet-alert"
          type="button"
          aria-label="Open the message from {bot.name}: {alert.text}"
          onclick={() => open(alert)}
        >
          <span class="pet-alert-title">{bot.name}</span>
          <span class="pet-alert-text">{alert.text}</span>
        </button>
      {:else}
        <p class="pet-alert-empty">Nothing new.</p>
      {/each}
    </div>
  {/if}
</div>
