<script lang="ts">
  import { DropdownMenu } from 'bits-ui';
  import { CalendarPlus, CircleHelp, MoreHorizontal, Pause, Play, Square, Sunrise, Trash2, TriangleAlert, Wallet } from '@lucide/svelte';
  import { tick } from 'svelte';
  import type { BotRecord } from '../../api';
  import { app } from '../../app-state.svelte';
  import {
    BOT_OUT_OF_BUDGET_EXPLANATION,
    botsState,
    botIsWorking,
    botWakeCap,
    botWakesToday,
    canStartBot,
    canWake,
    outOfBudget,
    wakeBlockedExplanation
  } from '../../bots-state.svelte';
  import { confirmDialog } from '../../confirm.svelte';
  import { formatDayDivider } from '../../format';
  import BotBudgetEditor from './BotBudgetEditor.svelte';
  import PetSprite from '../pets/PetSprite.svelte';
  import { petSprite } from '../../pets/pet-library.svelte';
  import { petState } from '../../pets/pet-state.svelte';

  // Bots M002: one sidebar row. The row container is not a button, so the open
  // action and the `...` trigger are siblings rather than nested buttons.
  let { bot }: { bot: BotRecord } = $props();

  let panel = $state<'' | 'budget' | 'temp'>('');
  // The menu content is portaled, so keep the exact trigger for focus return.
  let triggerEl = $state<HTMLElement | null>(null);

  const current = $derived(app.selectedConversationId === bot.conversation_id);
  /** The pet of the bot, when there is one to draw. */
  const sprite = $derived(petSprite(petState.binding(bot.id).spriteId));
  const pausedByOwner = $derived(bot.state === 'paused');
  const blocked = $derived(outOfBudget(bot));
  // Bots M003: a budget-paused row never shows the working indicator.
  const working = $derived(botIsWorking(bot));
  const wakeBlocked = $derived(wakeBlockedExplanation(bot));
  const nextWake = $derived(
    bot.next_wake_at_ms === null || bot.next_wake_at_ms === undefined
      ? 'No wake scheduled'
      : `Next wake ${formatDayDivider(bot.next_wake_at_ms)}`
  );
  const wakesToday = $derived(botWakesToday(bot));
  const wakeCap = $derived(botWakeCap(bot));
  // Pause is pointless while the system has already stopped the bot; Start is
  // the action the owner needs when allowance returns.
  const stateActionDisabled = $derived(pausedByOwner ? !canStartBot(bot) : blocked);

  async function toggleState() {
    if (stateActionDisabled) return;
    if (pausedByOwner) await app.resumeBot(bot.id);
    else await app.pauseBot(bot.id);
  }

  async function wakeNow() {
    if (!canWake(bot)) return;
    await app.wakeBot(bot.id);
  }

  async function stopWork() {
    await botsState.stop(bot.id);
  }

  async function retire() {
    const confirmed = await confirmDialog.ask({
      title: `Retire ${bot.name}?`,
      message:
        'The bot leaves the sidebar and stops running. Its conversation, its history, its coding workspace files, and its memory are kept; you can re-enlist it in Settings.',
      confirmLabel: 'Retire'
    });
    if (confirmed) await app.retireBot(bot.id);
  }

  function openPanel(next: 'budget' | 'temp') {
    panel = panel === next ? '' : next;
  }

  function onMenuOpenChange(open: boolean) {
    if (open) return;
    panel = '';
    // Escape or selecting an action closes the menu; return focus to the
    // trigger unless another surface (for example the retire dialog) took it.
    void tick().then(() => {
      const active = document.activeElement;
      if (active === document.body || (active instanceof Element && active.closest('.bot-menu-content'))) {
        triggerEl?.focus();
      }
    });
  }
</script>

<div
  class="nav-row bot-row"
  class:is-paused={bot.state === 'paused'}
  class:is-out-of-budget={blocked}
  class:is-current={current}
  data-bot-id={bot.id}
>
  <button
    class="bot-pet"
    class:is-expanded={petState.binding(bot.id).expanded}
    type="button"
    aria-label="Show {bot.name}'s pet"
    title="Show {bot.name}'s pet"
    onclick={() => petState.toggle(bot.id)}
  >
    {#if sprite}
      <PetSprite {sprite} size={32} />
    {/if}
  </button>

  <button
    class="bot-open"
    type="button"
    aria-current={current ? 'page' : undefined}
    onclick={() => app.openConversation(bot.conversation_id)}
  >
    <span class="bot-name">{bot.name}</span>
    {#if working}
      <span class="bot-working" data-bot-working>
        <span class="bot-working-dot" aria-hidden="true"></span>
        <span class="sr-only">Working</span>
      </span>
    {/if}
    {#if bot.state === 'paused'}
      <span class="sr-only">Paused</span>
    {/if}
    {#if blocked}
      <span class="sr-only">Out of budget</span>
    {/if}
    {#if bot.connection_problem}
      <span
        class="bot-warning"
        aria-label="Connection problem"
        title={bot.connection_error
          ? `The provider connection failed: ${bot.connection_error}`
          : 'The provider connection failed.'}
      >
        <TriangleAlert class="icon-sm" aria-hidden="true" />
      </span>
    {/if}
    {#if bot.pending_question || app.botHasPendingQuestion(bot.conversation_id)}
      <span class="bot-question" aria-label="Waiting for your answer" title="Waiting for your answer">
        <CircleHelp class="icon-sm" aria-hidden="true" />
      </span>
    {/if}
    {#if bot.unread_count > 0}
      <span
        class="nav-dot"
        aria-label="{bot.unread_count} unread notification{bot.unread_count === 1 ? '' : 's'}"
      ></span>
    {/if}
  </button>

  <DropdownMenu.Root onOpenChange={onMenuOpenChange}>
    <DropdownMenu.Trigger
      class="btn btn--ghost btn--icon btn--sm bot-menu"
      aria-label="Bot actions for {bot.name}"
      title="Bot actions for {bot.name}"
      onclick={(event: MouseEvent) => { triggerEl = event.currentTarget as HTMLElement; }}
    >
      <MoreHorizontal class="icon-sm" aria-hidden="true" />
    </DropdownMenu.Trigger>
    <DropdownMenu.ContentStatic class="menu-content menu-content--static bot-menu-content">
      <DropdownMenu.Item
        class="menu-item"
        disabled={wakeBlocked !== ''}
        onSelect={() => void wakeNow()}
      >
        <Sunrise class="icon-sm" aria-hidden="true" /> Wake now
      </DropdownMenu.Item>
      {#if wakeBlocked}
        <p class="menu-note" data-bot-wake-note>{wakeBlocked}</p>
      {/if}
      <p class="menu-note bot-wake-status">
        <span class="bot-wake-next">{nextWake}</span>
        <span class="bot-wake-count">Wakes today {wakesToday} / {wakeCap}</span>
      </p>
      <DropdownMenu.Item class="menu-item" closeOnSelect={false} onSelect={() => openPanel('budget')}>
        <Wallet class="icon-sm" aria-hidden="true" /> Budget…
      </DropdownMenu.Item>
      <DropdownMenu.Item class="menu-item" closeOnSelect={false} onSelect={() => openPanel('temp')}>
        <CalendarPlus class="icon-sm" aria-hidden="true" /> Temp increase
      </DropdownMenu.Item>
      {#if panel === 'budget'}
        <div class="menu-editor" data-bot-menu-panel="budget">
          <BotBudgetEditor {bot} section="budget" compact ondone={() => (panel = '')} />
        </div>
      {:else if panel === 'temp'}
        <div class="menu-editor" data-bot-menu-panel="temp">
          <BotBudgetEditor {bot} section="temp" compact ondone={() => (panel = '')} />
        </div>
      {/if}
      <DropdownMenu.Separator class="menu-separator" />
      {#if bot.running_work}
        <DropdownMenu.Item class="menu-item" onSelect={() => void stopWork()}>
          <Square class="icon-sm" aria-hidden="true" /> Stop running work
        </DropdownMenu.Item>
      {/if}
      <DropdownMenu.Item
        class="menu-item"
        disabled={stateActionDisabled}
        onSelect={() => void toggleState()}
      >
        {#if pausedByOwner}
          <Play class="icon-sm" aria-hidden="true" /> Start
        {:else}
          <Pause class="icon-sm" aria-hidden="true" /> Pause
        {/if}
      </DropdownMenu.Item>
      {#if blocked && panel === '' && wakeBlocked !== BOT_OUT_OF_BUDGET_EXPLANATION}
        <p class="menu-note">{BOT_OUT_OF_BUDGET_EXPLANATION}</p>
      {/if}
      <DropdownMenu.Separator class="menu-separator" />
      <DropdownMenu.Item class="menu-item menu-item--danger" onSelect={() => void retire()}>
        <Trash2 class="icon-sm" aria-hidden="true" /> Retire
      </DropdownMenu.Item>
    </DropdownMenu.ContentStatic>
  </DropdownMenu.Root>
</div>
