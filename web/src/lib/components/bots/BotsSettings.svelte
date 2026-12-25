<script lang="ts">
  import type { BotRecord } from '../../api';
  import { app } from '../../app-state.svelte';
  import {
    BOT_OUT_OF_BUDGET_EXPLANATION,
    botLimit,
    canStartBot,
    outOfBudget
  } from '../../bots-state.svelte';
  import { confirmDialog } from '../../confirm.svelte';
  import Button from '../ui/Button.svelte';
  import BotBudgetEditor from './BotBudgetEditor.svelte';
  import BotChecksPanel from './BotChecksPanel.svelte';
  import BotIcon from './BotIcon.svelte';
  import BotMemoryPanel from './BotMemoryPanel.svelte';
  import BotMcpCapabilities from './BotMcpCapabilities.svelte';
  import BotModelEditor from './BotModelEditor.svelte';
  import BotWakePanel from './BotWakePanel.svelte';

  function stateLabel(bot: BotRecord): string {
    if (bot.state === 'paused') return 'Paused';
    if (bot.state === 'retired') return 'Retired';
    return 'Active';
  }

  async function retire(bot: BotRecord) {
    const confirmed = await confirmDialog.ask({
      title: `Retire ${bot.name}?`,
      message: 'The bot leaves the sidebar and stops running. Its conversation and its history, its coding workspace files, and its memory are kept; you can re-enlist it here.',
      confirmLabel: 'Retire'
    });
    if (confirmed) await app.retireBot(bot.id);
  }

  async function deletePermanently(bot: BotRecord) {
    const confirmed = await confirmDialog.ask({
      title: `Delete ${bot.name} permanently?`,
      message: `This permanently removes ${bot.name}'s conversation and its history, the coding workspace files, and the bot's memory. It cannot be undone.`,
      confirmLabel: 'Delete permanently',
      danger: true
    });
    if (confirmed) await app.deleteBot(bot.id);
  }
</script>

<div class="bots-settings">
  <div class="settings-row" id="settings-row-bots-active">
    <div class="settings-row-label">
      <h3>Active and paused</h3>
      <p>
        {app.activeBots.length} of {botLimit} bots in use. A bot opens as a conversation from the sidebar;
        retiring hides it without deleting anything.
      </p>
    </div>
    <div class="import-controls">
      <Button
        variant="primary"
        disabled={!app.canCreateBot || app.botActionBusy === 'create'}
        onclick={() => void app.createBot()}
      >
        {app.botActionBusy === 'create' ? 'Creating…' : 'New bot'}
      </Button>
    </div>
  </div>

  {#if !app.canCreateBot}
    <p class="hint bot-limit-hint">
      Three bots already exist. Retire one before creating another; the cap keeps their token budgets from multiplying.
    </p>
  {/if}
  {#if app.botsError}
    <p class="error-text" role="alert">{app.botsError}</p>
  {/if}

  {#if app.botsLoading && !app.bots.length}
    <p class="hint">Loading bots…</p>
  {:else if !app.bots.length}
    <p class="hint">No bots yet. Create one to get a named assistant with its own conversation, memory and workspace.</p>
  {:else if app.activeBots.length}
    <p class="hint bot-budget-copy">
      Each bot gets a daily token budget for its own local day. Usage charges input plus output tokens;
      cached tokens are recorded but not charged. A temporary increase raises the allowance until the
      next local midnight.
    </p>
    <ul class="bot-settings-list" aria-label="Active and paused bots">
      {#each app.activeBots as bot (bot.id)}
        {@const blocked = outOfBudget(bot)}
        <li class="bot-settings-row" data-bot-id={bot.id}>
          <div class="bot-settings-head">
            <BotIcon icon={bot.icon} color={bot.color} size={18} />
            <div class="bot-settings-copy">
              <span class="bot-settings-name">{bot.name}</span>
              <span class="bot-settings-meta">
                {stateLabel(bot)}{#if bot.onboarding === 'pending'} · Onboarding pending{/if}
              </span>
              {#if blocked}
                <span class="badge badge--warning bot-settings-badge">Out of budget</span>
              {/if}
            </div>
            <div class="bot-settings-actions">
              {#if bot.state === 'paused'}
                <Button
                  variant="secondary"
                  size="sm"
                  label="Resume {bot.name}"
                  title={blocked ? BOT_OUT_OF_BUDGET_EXPLANATION : undefined}
                  disabled={app.botActionBusy === bot.id || !canStartBot(bot)}
                  onclick={() => void app.resumeBot(bot.id)}
                >
                  Resume
                </Button>
              {:else}
                <Button
                  variant="secondary"
                  size="sm"
                  label="Pause {bot.name}"
                  title={blocked ? BOT_OUT_OF_BUDGET_EXPLANATION : undefined}
                  disabled={app.botActionBusy === bot.id || blocked}
                  onclick={() => void app.pauseBot(bot.id)}
                >
                  Pause
                </Button>
              {/if}
              <Button
                variant="ghost"
                size="sm"
                label="Retire {bot.name}"
                disabled={app.botActionBusy === bot.id}
                onclick={() => void retire(bot)}
              >
                Retire
              </Button>
            </div>
          </div>
          <BotBudgetEditor {bot} section="all" />
          <BotModelEditor {bot} />
          <BotWakePanel {bot} />
          <BotChecksPanel {bot} />
          <BotMemoryPanel {bot} />
          <BotMcpCapabilities {bot} />
        </li>
      {/each}
    </ul>
  {/if}

  {#if app.retiredBots.length}
    <div class="settings-subsection bots-retired">
      <div class="settings-row" id="settings-row-bots-retired">
        <div class="settings-row-label">
          <h3>Retired</h3>
          <p>Retired bots leave the sidebar. Re-enlisting restores the bot; deleting is permanent.</p>
        </div>
      </div>
      <ul class="bot-settings-list" aria-label="Retired bots">
        {#each app.retiredBots as bot (bot.id)}
          <li class="bot-settings-row" data-bot-id={bot.id}>
            <div class="bot-settings-head">
              <BotIcon icon={bot.icon} color={bot.color} size={18} />
              <div class="bot-settings-copy">
                <span class="bot-settings-name">{bot.name}</span>
                <span class="bot-settings-meta">{stateLabel(bot)}</span>
              </div>
              <div class="bot-settings-actions">
                <Button
                  variant="secondary"
                  size="sm"
                  label="Re-enlist {bot.name}"
                  disabled={app.botActionBusy === bot.id}
                  onclick={() => void app.reenlistBot(bot.id)}
                >
                  Re-enlist
                </Button>
                <Button
                  variant="danger"
                  size="sm"
                  label="Delete {bot.name} permanently"
                  disabled={app.botActionBusy === bot.id}
                  onclick={() => void deletePermanently(bot)}
                >
                  Delete permanently
                </Button>
              </div>
            </div>
          </li>
        {/each}
      </ul>
    </div>
  {/if}
</div>

<style>
  .bots-settings {
    display: grid;
    gap: 12px;
  }

  .bots-settings .settings-row:first-child {
    margin-top: 0;
  }

  .bot-limit-hint {
    margin: 0;
  }

  .bot-budget-copy {
    margin: 0;
  }

  /* Budget token fields stay compact in the settings row instead of
     stretching into full-width text-like inputs. */
  .bots-settings :global(.bot-settings-row .bot-budget-form input[type='number']) {
    width: min(100%, 12rem);
    justify-self: start;
  }

  .bot-settings-list {
    display: grid;
    gap: 8px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .bot-settings-row {
    display: grid;
    gap: 10px;
    min-width: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    padding: 8px 10px;
  }

  .bot-settings-head {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .bot-settings-copy {
    display: grid;
    gap: 2px;
    min-width: 0;
  }

  .bot-settings-badge {
    justify-self: start;
    margin-top: 2px;
  }

  .bot-settings-name {
    overflow: hidden;
    font-weight: 650;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .bot-settings-meta {
    color: var(--muted);
    font-size: var(--fs-md);
  }

  .bot-settings-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-left: auto;
  }

  .bots-retired {
    margin-top: 6px;
  }
</style>
