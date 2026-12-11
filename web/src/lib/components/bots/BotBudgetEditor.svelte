<script lang="ts">
  import { tick } from 'svelte';
  import type { BotRecord } from '../../api';
  import { app } from '../../app-state.svelte';
  import {
    BOT_OUT_OF_BUDGET_EXPLANATION,
    botBudgetMax,
    botDailyBudgetDefault,
    formatTokenCount,
    outOfBudget
  } from '../../bots-state.svelte';
  import { formatAbsoluteTimestamp } from '../../format';
  import Button from '../ui/Button.svelte';

  // Bots M002: one shared editor for the sidebar `...` menu and the Settings
  // Bots subsection. The menu renders one section at a time; Settings both.
  let {
    bot,
    section = 'all',
    compact = false,
    ondone = () => {}
  }: {
    bot: BotRecord;
    section?: 'budget' | 'temp' | 'all';
    compact?: boolean;
    ondone?: () => void;
  } = $props();

  const showBudget = $derived(section !== 'temp');
  const showTemp = $derived(section !== 'budget');
  const busy = $derived(app.botActionBusy === bot.id);
  const blocked = $derived(outOfBudget(bot));
  const usedToday = $derived(bot.usage_today ?? 0);
  const dailyBudget = $derived(bot.daily_token_budget ?? botDailyBudgetDefault);
  const allowance = $derived(bot.allowance_today ?? dailyBudget);
  const remaining = $derived(bot.remaining_today ?? Math.max(0, allowance - usedToday));
  const tempExtra = $derived(bot.temp_budget_extra ?? 0);
  const tempUntil = $derived(bot.temp_budget_until_ms ?? null);
  // Bots M007: a call whose provider reported no usage is recorded in the
  // ledger with zero tokens, so it is counted here but never moves usage_today.
  // Absent on a pre-M007 server, which has nothing to report.
  const unmeteredCalls = $derived(
    typeof bot.unmetered_today === 'number' && Number.isFinite(bot.unmetered_today)
      ? Math.max(0, Math.trunc(bot.unmetered_today))
      : 0
  );
  const unmeteredCopy = $derived(
    `${unmeteredCalls.toLocaleString()} ${unmeteredCalls === 1 ? 'call' : 'calls'} reported no usage today. They are recorded but cannot be charged.`
  );
  // Memory M009: extraction calls made on the bot's behalf are charged to its
  // own ledger, so the memory share of today's usage is visible. Absent on a
  // pre-M009 server, which charged nothing for memory work.
  const memoryWorkTokens = $derived(
    typeof bot.memory_work_tokens_today === 'number' &&
      Number.isFinite(bot.memory_work_tokens_today)
      ? Math.max(0, Math.trunc(bot.memory_work_tokens_today))
      : 0
  );
  const memoryWorkCalls = $derived(
    typeof bot.memory_work_calls_today === 'number' && Number.isFinite(bot.memory_work_calls_today)
      ? Math.max(0, Math.trunc(bot.memory_work_calls_today))
      : 0
  );
  const memoryWorkCopy = $derived(
    `Background memory work: ${formatTokenCount(memoryWorkTokens)} tokens across ${memoryWorkCalls.toLocaleString()} ${memoryWorkCalls === 1 ? 'call' : 'calls'} today. Already included above.`
  );

  // The draft starts from the row the editor opened with; a successful save
  // refreshes the same value, so it never needs to chase later list refreshes.
  // svelte-ignore state_referenced_locally
  let budgetDraft = $state<number | undefined>(bot.daily_token_budget ?? botDailyBudgetDefault);
  let tempDraft = $state<number | undefined>(undefined);
  let budgetInput = $state<HTMLInputElement | null>(null);
  let tempInput = $state<HTMLInputElement | null>(null);

  // The menu panel replaces the menu item that opened it, so land focus in the
  // field. Settings keeps normal document focus order.
  $effect(() => {
    if (!compact) return;
    const target = section === 'temp' ? tempInput : budgetInput;
    void tick().then(() => target?.focus());
  });

  async function saveBudget(event: SubmitEvent) {
    event.preventDefault();
    if (budgetDraft === undefined) return;
    const saved = await app.setBotDailyBudget(bot.id, budgetDraft);
    if (saved) ondone();
  }

  async function applyTempIncrease(event: SubmitEvent) {
    event.preventDefault();
    if (tempDraft === undefined) return;
    const applied = await app.tempIncreaseBot(bot.id, tempDraft);
    if (applied) {
      tempDraft = undefined;
      ondone();
    }
  }

  function cancel() {
    budgetDraft = bot.daily_token_budget ?? botDailyBudgetDefault;
    tempDraft = undefined;
    ondone();
  }
</script>

<div class="bot-budget" class:bot-budget--compact={compact}>
  {#if blocked}
    <div class="bot-budget-out" role="status">
      {#if compact}
        <span class="badge badge--warning">Out of budget</span>
      {/if}
      <span class="hint">{BOT_OUT_OF_BUDGET_EXPLANATION}</span>
    </div>
  {/if}

  {#if showBudget}
    <p class="bot-budget-usage">
      Today: {formatTokenCount(usedToday)} used of {formatTokenCount(allowance)} allowed ·
      {formatTokenCount(remaining)} remaining.
    </p>
    {#if unmeteredCalls > 0}
      <p class="bot-budget-unmetered">{unmeteredCopy}</p>
    {/if}
    {#if memoryWorkCalls > 0}
      <p class="bot-budget-memory">{memoryWorkCopy}</p>
    {/if}
    <form class="bot-budget-form" onsubmit={(event) => void saveBudget(event)} novalidate>
      <label class="field">
        <span>Daily token budget</span>
        <input
          class="input"
          type="number"
          min="0"
          max={botBudgetMax}
          step="1"
          inputmode="numeric"
          aria-label="Daily token budget for {bot.name}"
          bind:this={budgetInput}
          bind:value={budgetDraft}
          disabled={busy}
        />
      </label>
      <p class="hint">Allowance today: {formatTokenCount(dailyBudget)} tokens per local day.</p>
      <div class="inline-actions">
        <Button
          variant="secondary"
          size="sm"
          type="submit"
          label="Save daily budget for {bot.name}"
          disabled={busy || budgetDraft === undefined}
        >
          {busy ? 'Saving…' : 'Save'}
        </Button>
        {#if compact}
          <Button variant="ghost" size="sm" label="Cancel budget edit for {bot.name}" onclick={cancel}>
            Cancel
          </Button>
        {/if}
      </div>
    </form>
    {#if !compact}
      <p class="hint">The budget is per local day. Cached tokens are recorded but not charged.</p>
    {/if}
  {/if}

  {#if showTemp}
    <p class="bot-budget-extra">
      {#if tempExtra > 0}
        Temporary increase: {formatTokenCount(tempExtra)} tokens{#if tempUntil !== null} · expires
          {formatAbsoluteTimestamp(tempUntil)}{/if}
      {:else}
        No temporary increase is active.
      {/if}
    </p>
    <form class="bot-budget-form" onsubmit={(event) => void applyTempIncrease(event)} novalidate>
      <label class="field">
        <span>Temporary increase (tokens)</span>
        <input
          class="input"
          type="number"
          min="1"
          max={botBudgetMax}
          step="1"
          inputmode="numeric"
          aria-label="Temporary increase for {bot.name}"
          bind:this={tempInput}
          bind:value={tempDraft}
          disabled={busy}
        />
      </label>
      <p class="hint">Expires at the next local midnight; it is not added again tomorrow.</p>
      <div class="inline-actions">
        <Button
          variant="secondary"
          size="sm"
          type="submit"
          label="Apply temporary increase for {bot.name}"
          disabled={busy || tempDraft === undefined || tempDraft < 1}
        >
          {busy ? 'Applying…' : 'Apply'}
        </Button>
        {#if compact}
          <Button variant="ghost" size="sm" label="Cancel temporary increase for {bot.name}" onclick={cancel}>
            Cancel
          </Button>
        {/if}
      </div>
    </form>
  {/if}
</div>

<style>
  .bot-budget {
    display: grid;
    gap: 8px;
    min-width: 0;
  }

  .bot-budget--compact {
    gap: 7px;
  }

  .bot-budget-out {
    display: grid;
    gap: 4px;
    justify-items: start;
  }

  .bot-budget-usage,
  .bot-budget-extra,
  .bot-budget-memory,
  .bot-budget-unmetered {
    margin: 0;
    color: var(--muted);
    font-size: var(--fs-md);
    line-height: 1.5;
  }

  .bot-budget-usage {
    color: var(--text);
  }

  .bot-budget-form {
    display: grid;
    gap: 6px;
    min-width: 0;
  }

  .bot-budget-form .input {
    min-height: 36px;
    padding: 6px 9px;
    font-size: var(--fs-lg);
  }
</style>
