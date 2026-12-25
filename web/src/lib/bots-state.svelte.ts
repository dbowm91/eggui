// An owner bot is a named assistant that owns one conversation, a
// hidden memory project and (lazily) a coding workspace. The list drives the
// sidebar rows and the Settings Bots subsection.

import {
  bots as fetchBots,
  botChecks as botChecksApi,
  applyMemoryProposal as applyMemoryProposalApi,
  bulkApplyMemoryProposals as bulkApplyMemoryProposalsApi,
  bulkRejectMemoryProposals as bulkRejectMemoryProposalsApi,
  botContinuity as botContinuityApi,
  botMemoryProposals as botMemoryProposalsApi,
  botContextPreview as botContextPreviewApi,
  botWakes as botWakesApi,
  createBot as createBotApi,
  deleteBot as deleteBotApi,
  deleteBotCheck as deleteBotCheckApi,
  dreamBot as dreamBotApi,
  patchBot,
  patchBotCheck as patchBotCheckApi,
  pauseBot as pauseBotApi,
  rejectMemoryProposal as rejectMemoryProposalApi,
  reenlistBot as reenlistBotApi,
  resumeBot as resumeBotApi,
  retireBot as retireBotApi,
  runBotCheck as runBotCheckApi,
  stopBot as stopBotApi,
  tempIncreaseBot as tempIncreaseBotApi,
  wakeBot as wakeBotApi,
  ApiRequestError,
  type BotCheck,
  type BotCheckPatch,
  type BotContinuity,
  type MemoryProposal,
  type MemoryProposalListWithExpiry,
  type BotContextPreview,
  type BotRecord,
  type BotWakeRecord,
  type Connection
} from './api';
import { toasts } from './toasts.svelte';

/** ADR-0019: the store caps non-retired bots so a runaway configuration cannot multiply the budget. */
export const botLimit = 3;

/** A new bot starts with 500,000,000 tokens per local day. */
export const botDailyBudgetDefault = 1_000_000_000;
/** The PATCH route accepts 0..10,000,000,000. */
export const botBudgetMax = 10_000_000_000;
export const BOT_OUT_OF_BUDGET_EXPLANATION =
  'Out of budget for today. Raise the daily budget or add a temporary increase to start this bot.';

/** Wake pacing: a new bot starts with 288 wakes per local day. */
export const botWakeCapDefault = 288;
/** Wake pacing: the PATCH route accepts 1..288. */
export const botWakeCapMin = 1;
export const botWakeCapMax = 288;
/** The sentence the panel shows for a draft outside the accepted range.
 * It matches the server's `invalid_wake_cap` sentence so both paths read alike. */
export const BOT_WAKE_CAP_INVALID_MESSAGE = 'The daily wake ceiling must be between 1 and 288.';
/** The Settings panel asks for a short history, not the full log. */
export const botWakeHistoryLimit = 10;
export const BOT_PAUSED_WAKE_EXPLANATION = 'This bot is paused. Start it before waking it.';
export const BOT_RETIRED_WAKE_EXPLANATION = 'This bot is retired. Re-enlist it before waking it.';

/** The server schedules the daily dream at 03:00 local by default. */
export const botDreamHourDefault = 3;
export const botDreamHourMin = 0;
export const botDreamHourMax = 23;

/** Tokens are exact integers; they are never shown as currency. */
export function formatTokenCount(tokens: number | null | undefined): string {
  const value = typeof tokens === 'number' && Number.isFinite(tokens) ? Math.trunc(tokens) : 0;
  return Math.max(0, value).toLocaleString();
}

/**
 * A row is out of budget when the system paused it or its remaining allowance
 * is zero. Missing fields mean an older server and are treated as available.
 */
export function outOfBudget(bot: BotRecord): boolean {
  if (bot.budget_paused === true) return true;
  return typeof bot.remaining_today === 'number' && bot.remaining_today <= 0;
}

/** ADR-0019: the owner cannot start a bot whose remaining budget is zero. */
export function canStartBot(bot: BotRecord): boolean {
  if (bot.state === 'retired') return false;
  return !outOfBudget(bot);
}

/**
 * The server refuses a manual wake for a paused or retired bot and
 * for one without budget. The explanation is what the menu and Settings show
 * next to the disabled action, so the reason is never implied by styling.
 */
export function wakeBlockedExplanation(bot: BotRecord): string {
  if (bot.state === 'retired') return BOT_RETIRED_WAKE_EXPLANATION;
  // The budget is the harder blocker: Start is disabled while it is spent, so a
  // paused bot must explain the budget rather than tell the owner to start it.
  if (outOfBudget(bot)) return BOT_OUT_OF_BUDGET_EXPLANATION;
  if (bot.state === 'paused') return BOT_PAUSED_WAKE_EXPLANATION;
  return '';
}

export function canWake(bot: BotRecord): boolean {
  return wakeBlockedExplanation(bot) === '';
}

/**
 * A dream is a wake, so it is refused for exactly the same states.
 * The explanation is the shared one; the Memory panel does not restate it.
 */
export function dreamBlockedExplanation(bot: BotRecord): string {
  return wakeBlockedExplanation(bot);
}

export function canDream(bot: BotRecord): boolean {
  return canWake(bot);
}

/** A earlier server omits `dream_hour`; the panel then shows the server default. */
export function botDreamHour(bot: BotRecord): number {
  const hour = bot.dream_hour;
  if (
    typeof hour !== 'number'
    || !Number.isInteger(hour)
    || hour < botDreamHourMin
    || hour > botDreamHourMax
  ) {
    return botDreamHourDefault;
  }
  return hour;
}

/** A summary's through-message is identified by a short prefix, never the full id. */
export function messageIdPrefix(id: string | null | undefined, length = 8): string {
  return (id ?? '').trim().slice(0, Math.max(1, length));
}

/** A earlier server omits the cap; the row then shows the server default. */
export function botWakeCap(bot: BotRecord): number {
  const cap = bot.wake_cap_per_day;
  return typeof cap === 'number' && Number.isFinite(cap) && cap > 0 ? Math.trunc(cap) : botWakeCapDefault;
}

export function botWakesToday(bot: BotRecord): number {
  const today = bot.wakes_today;
  return typeof today === 'number' && Number.isFinite(today) && today > 0 ? Math.trunc(today) : 0;
}

/**
 * Wake pacing: consecutive wakes that did no work. Zero means no backoff; a
 * missing field is a server before the change and is also treated as none.
 */
export function botIdleWakeStreak(bot: BotRecord): number {
  const streak = bot.idle_wake_streak;
  return typeof streak === 'number' && Number.isFinite(streak) && streak > 0
    ? Math.trunc(streak)
    : 0;
}

/**
 * A wake is in flight only while the server says so. An out-of-budget row
 * never shows the indicator: the budget pause is the state the owner must see.
 */
export function botIsWorking(bot: BotRecord): boolean {
  return bot.wake_running === true && !outOfBudget(bot);
}

/**
 * The explicit provider binding, or null when the owner has not
 * bound one. A half pair never counts: the server keeps the two columns in
 * lockstep, so a lone id is treated as unbound rather than guessed.
 */
export function botModelBinding(
  bot: BotRecord
): { connectionId: string; modelId: string } | null {
  const connectionId = bot.model_connection_id?.trim() ?? '';
  const modelId = bot.model_id?.trim() ?? '';
  return connectionId && modelId ? { connectionId, modelId } : null;
}

/** A connection id stays visible when discovery no longer knows the connection. */
export function botConnectionLabel(connectionId: string, connections: Connection[]): string {
  return connections.find(connection => connection.id === connectionId)?.name ?? connectionId;
}

/**
 * The bot that owns a conversation, or undefined for an ordinary
 * chat. A bot has exactly one conversation, so this is a direct lookup.
 */
export function botForConversation(
  bots: BotRecord[],
  conversationId: string | null | undefined
): BotRecord | undefined {
  const id = conversationId?.trim() ?? '';
  return id ? bots.find(bot => bot.conversation_id === id) : undefined;
}

/** The wake history is newest first; ties fall back to the id for a stable list. */
function newestWakesFirst(rows: BotWakeRecord[]): BotWakeRecord[] {
  return [...rows].sort(
    (left, right) => right.created_at_ms - left.created_at_ms || right.id.localeCompare(left.id)
  );
}

function messageOf(cause: unknown, fallback: string): string {
  return cause instanceof Error && cause.message ? cause.message : fallback;
}

function proposalItemErrorsFrom(cause: unknown): Record<string, string> {
  if (!(cause instanceof ApiRequestError) || !cause.payload || typeof cause.payload !== 'object') return {};
  const payload = cause.payload as Record<string, unknown>;
  const output: Record<string, string> = {};
  const candidates = [payload.errors, payload.per_item_errors, payload.item_errors, payload.items];
  for (const candidate of candidates) {
    const entries: Array<[string | undefined, unknown]> = Array.isArray(candidate)
      ? candidate.map(value => [undefined, value])
      : candidate && typeof candidate === 'object' ? Object.entries(candidate) : [];
    for (const [key, value] of entries) {
      if (!value || typeof value !== 'object') continue;
      const item = value as Record<string, unknown>;
      const id = typeof item.id === 'string' ? item.id : typeof item.proposal_id === 'string' ? item.proposal_id : key;
      if (!id) continue;
      const code = typeof item.code === 'string' ? item.code : '';
      const message = typeof item.message === 'string' ? item.message : '';
      output[id] = [code, message].filter(Boolean).join(': ') || 'The proposal could not be applied.';
    }
  }
  return output;
}

class BotsState {
  bots = $state<BotRecord[]>([]);
  loading = $state(false);
  error = $state('');
  /** The bot id (or `create`) whose lifecycle request is in flight. */
  actionBusy = $state('');
  /**
   * The recent wake history of every panel that has opened, keyed by
   * bot id. It is only fetched on demand, never on a timer.
   */
  wakeHistory = $state<Record<string, BotWakeRecord[]>>({});
  wakeHistoryLoading = $state<Record<string, boolean>>({});
  wakeHistoryError = $state<Record<string, string>>({});
  /** Per-bot request token: an older response never overwrites a newer one. */
  private wakeRequests = new Map<string, number>();
  /**
   * The checks of every Settings panel that has opened, keyed by
   * bot id. Fetched on demand; the workspace signal refreshes only the panels
   * that already loaded, so a completed run updates without a timer.
   */
  checksByBot = $state<Record<string, BotCheck[]>>({});
  checksLoading = $state<Record<string, boolean>>({});
  checksError = $state<Record<string, string>>({});
  /** The check id whose pause/resume/run/delete request is in flight. */
  checkBusy = $state<Record<string, string>>({});
  /** The server's plain sentence for a refused check action, keyed by check id. */
  checkActionError = $state<Record<string, string>>({});
  private checkRequests = new Map<string, number>();
  /**
   * The continuity payload of every memory panel that has opened,
   * keyed by bot id. Fetched on demand; the workspace signal refreshes only the
   * panels that already loaded.
   */
  continuityByBot = $state<Record<string, BotContinuity>>({});
  continuityLoading = $state<Record<string, boolean>>({});
  continuityError = $state<Record<string, string>>({});
  /** The server's plain sentence for a refused dream-hour save. */
  dreamHourError = $state<Record<string, string>>({});
  private continuityRequests = new Map<string, number>();
  /**
   * The composed-context preview of every Context panel that has
   * opened, keyed by bot id. It is fetched on demand and never persisted.
   */
  contextPreviewByBot = $state<Record<string, BotContextPreview>>({});
  contextPreviewLoading = $state<Record<string, boolean>>({});
  contextPreviewError = $state<Record<string, string>>({});
  private contextPreviewRequests = new Map<string, number>();
  /** The branch each loaded preview used, so a workspace change refreshes it faithfully. */
  private contextPreviewBranches = new Map<string, string>();
  /**
   * The owner's memory-proposal review queue, keyed by bot id and
   * filtered by status. The panel loads it on open; apply/reject refetch it.
   */
  proposalsByBot = $state<Record<string, MemoryProposalListWithExpiry>>({});
  proposalsLoading = $state<Record<string, boolean>>({});
  proposalsError = $state<Record<string, string>>({});
  proposalItemErrors = $state<Record<string, Record<string, string>>>({});
  /** The status filter each loaded queue used, so a refresh is faithful. */
  proposalStatusByBot = $state<Record<string, MemoryProposal['status']>>({});
  private proposalRequests = new Map<string, number>();
  /** The server's plain sentence for a refused model binding. */
  modelError = $state<Record<string, string>>({});
  /** Wake pacing: the refusal sentence for a wake-ceiling save. */
  wakeCapError = $state<Record<string, string>>({});
  private loadToken = 0;

  /** Non-retired bots: active and paused both keep a sidebar row. */
  get activeBots(): BotRecord[] {
    return this.bots.filter(bot => bot.state !== 'retired');
  }

  get retiredBots(): BotRecord[] {
    return this.bots.filter(bot => bot.state === 'retired');
  }

  get canCreate(): boolean {
    return this.activeBots.length < botLimit;
  }

  /** Rows whose allowance is spent; Settings and the sidebar share this predicate. */
  get outOfBudgetBots(): BotRecord[] {
    return this.activeBots.filter(outOfBudget);
  }

  isOutOfBudget(bot: BotRecord): boolean {
    return outOfBudget(bot);
  }

  canStart(bot: BotRecord): boolean {
    return canStartBot(bot);
  }

  canWake(bot: BotRecord): boolean {
    return canWake(bot);
  }

  canDream(bot: BotRecord): boolean {
    return canDream(bot);
  }

  /** The bot owning a conversation, or undefined for an ordinary chat. */
  botForConversation(conversationId: string | null | undefined): BotRecord | undefined {
    return botForConversation(this.bots, conversationId);
  }

  /** The last preview for a bot, or null before it loads. */
  contextPreview(id: string): BotContextPreview | null {
    return this.contextPreviewByBot[id] ?? null;
  }

  contextPreviewIsLoading(id: string): boolean {
    return this.contextPreviewLoading[id] === true;
  }

  contextPreviewErrorFor(id: string): string {
    return this.contextPreviewError[id] ?? '';
  }

  /** The refusal sentence for a model-binding save, empty otherwise. */
  modelErrorFor(id: string): string {
    return this.modelError[id] ?? '';
  }

  /** Wake pacing: the refusal sentence for a wake-ceiling save, empty otherwise. */
  wakeCapErrorFor(id: string): string {
    return this.wakeCapError[id] ?? '';
  }

  /** Rows the Settings wake panel renders, newest first. */
  wakesFor(id: string): BotWakeRecord[] {
    return this.wakeHistory[id] ?? [];
  }

  wakesLoading(id: string): boolean {
    return this.wakeHistoryLoading[id] === true;
  }

  wakesError(id: string): string {
    return this.wakeHistoryError[id] ?? '';
  }

  /** Rows the Settings checks panel renders, in the server's order. */
  checksFor(id: string): BotCheck[] {
    return this.checksByBot[id] ?? [];
  }

  checksLoadingFor(id: string): boolean {
    return this.checksLoading[id] === true;
  }

  checksErrorFor(id: string): string {
    return this.checksError[id] ?? '';
  }

  /** The in-flight action of a check, or an empty string when it is idle. */
  checkBusyAction(checkId: string): string {
    return this.checkBusy[checkId] ?? '';
  }

  checkErrorFor(checkId: string): string {
    return this.checkActionError[checkId] ?? '';
  }

  /**
   * Load a bot's recent wakes. Settings calls this when a wake
   * panel opens; the workspace signal refreshes the panels already loaded.
   */
  async loadWakes(botId: string, limit = botWakeHistoryLimit): Promise<void> {
    const token = (this.wakeRequests.get(botId) ?? 0) + 1;
    this.wakeRequests.set(botId, token);
    this.wakeHistoryLoading = { ...this.wakeHistoryLoading, [botId]: true };
    try {
      const rows = await botWakesApi(botId, limit);
      if (this.wakeRequests.get(botId) !== token) return;
      this.wakeHistory = { ...this.wakeHistory, [botId]: newestWakesFirst(rows) };
      this.wakeHistoryError = { ...this.wakeHistoryError, [botId]: '' };
    } catch (cause) {
      if (this.wakeRequests.get(botId) !== token) return;
      this.wakeHistoryError = {
        ...this.wakeHistoryError,
        [botId]: messageOf(cause, 'Wake history could not be loaded.')
      };
    } finally {
      if (this.wakeRequests.get(botId) === token) {
        this.wakeHistoryLoading = { ...this.wakeHistoryLoading, [botId]: false };
      }
    }
  }

  /**
   * Load a bot's checks. Settings calls this when a checks panel
   * opens; the workspace signal refreshes the panels already loaded.
   */
  async loadChecks(botId: string): Promise<void> {
    const token = (this.checkRequests.get(botId) ?? 0) + 1;
    this.checkRequests.set(botId, token);
    this.checksLoading = { ...this.checksLoading, [botId]: true };
    try {
      const rows = await botChecksApi(botId);
      if (this.checkRequests.get(botId) !== token) return;
      this.checksByBot = { ...this.checksByBot, [botId]: rows };
      this.checksError = { ...this.checksError, [botId]: '' };
    } catch (cause) {
      if (this.checkRequests.get(botId) !== token) return;
      this.checksError = {
        ...this.checksError,
        [botId]: messageOf(cause, 'Checks could not be loaded.')
      };
    } finally {
      if (this.checkRequests.get(botId) === token) {
        this.checksLoading = { ...this.checksLoading, [botId]: false };
      }
    }
  }

  /** A panel that has loaded or is loading continuity refreshes with the bot. */
  private continuityPanelActive(id: string): boolean {
    return this.continuityByBot[id] !== undefined || this.continuityLoading[id] === true;
  }

  /** The last continuity payload for a bot, or null before it loads. */
  continuity(id: string): BotContinuity | null {
    return this.continuityByBot[id] ?? null;
  }

  continuityIsLoading(id: string): boolean {
    return this.continuityLoading[id] === true;
  }

  continuityErrorFor(id: string): string {
    return this.continuityError[id] ?? '';
  }

  /** The refusal sentence for a dream-hour save, empty after a save or a retry. */
  dreamHourErrorFor(id: string): string {
    return this.dreamHourError[id] ?? '';
  }

  /** The loaded proposal queue for one bot, or null before a load. */
  memoryProposals(id: string): MemoryProposalListWithExpiry | null {
    return this.proposalsByBot[id] ?? null;
  }

  memoryProposalsAreLoading(id: string): boolean {
    return this.proposalsLoading[id] === true;
  }

  memoryProposalsErrorFor(id: string): string {
    return this.proposalsError[id] ?? '';
  }

  memoryProposalItemErrorsFor(botId: string): Record<string, string> {
    return this.proposalItemErrors[botId] ?? {};
  }

  memoryProposalStatus(id: string): MemoryProposal['status'] {
    return this.proposalStatusByBot[id] ?? 'pending';
  }

  /** Load the owner's review queue for one status. */
  async loadMemoryProposals(
    botId: string,
    status: MemoryProposal['status'] = 'pending'
  ): Promise<void> {
    const token = (this.proposalRequests.get(botId) ?? 0) + 1;
    this.proposalRequests.set(botId, token);
    this.proposalStatusByBot = { ...this.proposalStatusByBot, [botId]: status };
    this.proposalsLoading = { ...this.proposalsLoading, [botId]: true };
    try {
      const payload = await botMemoryProposalsApi(botId, status);
      if (this.proposalRequests.get(botId) !== token) return;
      this.proposalsByBot = { ...this.proposalsByBot, [botId]: payload };
      this.proposalsError = { ...this.proposalsError, [botId]: '' };
    } catch (cause) {
      if (this.proposalRequests.get(botId) !== token) return;
      this.proposalsError = {
        ...this.proposalsError,
        [botId]: messageOf(cause, 'The memory proposals could not be loaded.')
      };
    } finally {
      if (this.proposalRequests.get(botId) === token) {
        this.proposalsLoading = { ...this.proposalsLoading, [botId]: false };
      }
    }
  }

  /** Apply one proposal as the owner. A protected target is confirmed by the caller. */
  async applyMemoryProposal(
    botId: string,
    proposalId: string,
    confirmProtected = false
  ): Promise<boolean> {
    if (this.actionBusy) return false;
    this.actionBusy = botId;
    try {
      await applyMemoryProposalApi(botId, proposalId, confirmProtected);
      toasts.success('Memory proposal applied');
      await this.loadMemoryProposals(botId, this.memoryProposalStatus(botId));
      if (this.continuityPanelActive(botId)) await this.loadContinuity(botId);
      return true;
    } catch (cause) {
      toasts.error(messageOf(cause, 'The memory proposal could not be applied.'));
      return false;
    } finally {
      this.actionBusy = '';
    }
  }

  /** Reject one proposal. No memory is touched. */
  async rejectMemoryProposal(botId: string, proposalId: string): Promise<boolean> {
    if (this.actionBusy) return false;
    this.actionBusy = botId;
    try {
      await rejectMemoryProposalApi(botId, proposalId);
      toasts.success('Memory proposal rejected');
      await this.loadMemoryProposals(botId, this.memoryProposalStatus(botId));
      return true;
    } catch (cause) {
      toasts.error(messageOf(cause, 'The memory proposal could not be rejected.'));
      return false;
    } finally {
      this.actionBusy = '';
    }
  }

  /** Apply one all-or-nothing selection of pending proposals (1–100 unique ids). */
  async bulkApplyMemoryProposals(
    botId: string,
    proposalIds: string[],
    confirmProtected = false
  ): Promise<boolean> {
    const ids = Array.from(new Set(proposalIds.filter(Boolean))).slice(0, 100);
    if (!ids.length || this.actionBusy) return false;
    const queueStatus = this.memoryProposalStatus(botId);
    const existingErrors = { ...this.proposalItemErrors[botId] };
    ids.forEach(id => delete existingErrors[id]);
    this.proposalItemErrors = { ...this.proposalItemErrors, [botId]: existingErrors };
    this.actionBusy = botId;
    let succeeded = false;
    try {
      const result = confirmProtected
        ? await bulkApplyMemoryProposalsApi(botId, ids, true)
        : await bulkApplyMemoryProposalsApi(botId, ids);
      succeeded = true;
      toasts.success(`${result.applied} memory proposal${result.applied === 1 ? '' : 's'} applied.`);
    } catch (cause) {
      this.proposalItemErrors = { ...this.proposalItemErrors, [botId]: { ...existingErrors, ...proposalItemErrorsFrom(cause) } };
      toasts.error(messageOf(cause, 'The selected memory proposals could not be applied.'));
    } finally {
      await this.loadMemoryProposals(botId, queueStatus);
      if (succeeded && this.continuityPanelActive(botId)) await this.loadContinuity(botId);
      this.actionBusy = '';
    }
    return succeeded;
  }

  /** Reject one all-or-nothing selection of pending proposals (1–100 unique ids). */
  async bulkRejectMemoryProposals(botId: string, proposalIds: string[]): Promise<boolean> {
    const ids = Array.from(new Set(proposalIds.filter(Boolean))).slice(0, 100);
    if (!ids.length || this.actionBusy) return false;
    const queueStatus = this.memoryProposalStatus(botId);
    const existingErrors = { ...this.proposalItemErrors[botId] };
    ids.forEach(id => delete existingErrors[id]);
    this.proposalItemErrors = { ...this.proposalItemErrors, [botId]: existingErrors };
    this.actionBusy = botId;
    let succeeded = false;
    try {
      const result = await bulkRejectMemoryProposalsApi(botId, ids);
      succeeded = true;
      toasts.success(`${result.rejected} memory proposal${result.rejected === 1 ? '' : 's'} rejected.`);
    } catch (cause) {
      toasts.error(messageOf(cause, 'The selected memory proposals could not be rejected.'));
    } finally {
      await this.loadMemoryProposals(botId, queueStatus);
      this.actionBusy = '';
    }
    return succeeded;
  }

  /**
   * Load a bot's continuity note and summary diagnostics. The Memory
   * panel calls this when it opens; a failed refresh keeps the last payload.
   */
  async loadContinuity(botId: string): Promise<void> {
    const token = (this.continuityRequests.get(botId) ?? 0) + 1;
    this.continuityRequests.set(botId, token);
    this.continuityLoading = { ...this.continuityLoading, [botId]: true };
    try {
      const payload = await botContinuityApi(botId);
      if (this.continuityRequests.get(botId) !== token) return;
      this.continuityByBot = { ...this.continuityByBot, [botId]: payload };
      this.continuityError = { ...this.continuityError, [botId]: '' };
    } catch (cause) {
      if (this.continuityRequests.get(botId) !== token) return;
      this.continuityError = {
        ...this.continuityError,
        [botId]: messageOf(cause, 'The continuity note could not be loaded.')
      };
    } finally {
      if (this.continuityRequests.get(botId) === token) {
        this.continuityLoading = { ...this.continuityLoading, [botId]: false };
      }
    }
  }

  /**
   * Load the composed context the bot's next turn receives. The
   * optional branch selects the installed summary, exactly as a send would.
   * The Context panel calls this when it opens or the branch changes; a failed
   * refresh keeps the last payload and never blocks a send.
   */
  async loadContextPreview(
    botId: string,
    branchId = '',
    profile: 'chat' | 'wake' = 'chat',
    reason = ''
  ): Promise<void> {
    const branch = branchId.trim();
    const token = (this.contextPreviewRequests.get(botId) ?? 0) + 1;
    this.contextPreviewRequests.set(botId, token);
    this.contextPreviewBranches.set(botId, branch);
    this.contextPreviewLoading = { ...this.contextPreviewLoading, [botId]: true };
    try {
      const payload = await botContextPreviewApi(botId, branch || undefined, {
        profile,
        reason: reason.trim()
      });
      if (this.contextPreviewRequests.get(botId) !== token) return;
      this.contextPreviewByBot = { ...this.contextPreviewByBot, [botId]: payload };
      this.contextPreviewError = { ...this.contextPreviewError, [botId]: '' };
    } catch (cause) {
      if (this.contextPreviewRequests.get(botId) !== token) return;
      this.contextPreviewError = {
        ...this.contextPreviewError,
        [botId]: messageOf(cause, 'The bot context could not be loaded.')
      };
    } finally {
      if (this.contextPreviewRequests.get(botId) === token) {
        this.contextPreviewLoading = { ...this.contextPreviewLoading, [botId]: false };
      }
    }
  }

  async load(): Promise<void> {
    const token = ++this.loadToken;
    this.loading = true;
    this.error = '';
    try {
      const bots = await fetchBots();
      if (token !== this.loadToken) return;
      this.bots = bots;
    } catch (cause) {
      if (token === this.loadToken) this.error = messageOf(cause, 'Bots could not be loaded.');
    } finally {
      if (token === this.loadToken) this.loading = false;
    }
  }

  /** Drop workspace state on sign-out; in-flight responses are ignored. */
  reset(): void {
    this.loadToken += 1;
    this.bots = [];
    this.loading = false;
    this.error = '';
    this.actionBusy = '';
    this.wakeHistory = {};
    this.wakeHistoryLoading = {};
    this.wakeHistoryError = {};
    this.wakeRequests.clear();
    this.checksByBot = {};
    this.checksLoading = {};
    this.checksError = {};
    this.checkBusy = {};
    this.checkActionError = {};
    this.checkRequests.clear();
    this.continuityByBot = {};
    this.continuityLoading = {};
    this.continuityError = {};
    this.dreamHourError = {};
    this.continuityRequests.clear();
    this.contextPreviewByBot = {};
    this.contextPreviewLoading = {};
    this.contextPreviewError = {};
    this.contextPreviewRequests.clear();
    this.contextPreviewBranches.clear();
    this.proposalsByBot = {};
    this.proposalsLoading = {};
    this.proposalsError = {};
    this.proposalItemErrors = {};
    this.proposalStatusByBot = {};
    this.proposalRequests.clear();
    this.modelError = {};
    this.wakeCapError = {};
  }

  /**
   * A bot row carries an unread count, its name can change from chat and a wake
   * can start or finish, so any workspace change refetches the durable list.
   * The row payload never travels over the signal. Wake panels that have
   * already loaded refresh too; a panel that was never opened stays idle.
   */
  onWorkspaceChanged(_scope: string): void {
    void this.load();
    void this.refreshLoadedWakes();
    void this.refreshLoadedChecks();
    void this.refreshLoadedContinuity();
    void this.refreshLoadedPreviews();
    void this.refreshLoadedProposals();
  }

  private async refreshLoadedPreviews(): Promise<void> {
    const botIds = Object.keys(this.contextPreviewByBot);
    if (!botIds.length) return;
    await Promise.all(
      botIds.map(id => this.loadContextPreview(id, this.contextPreviewBranches.get(id) ?? ''))
    );
  }

  private async refreshLoadedWakes(): Promise<void> {
    const botIds = Object.keys(this.wakeHistory);
    if (!botIds.length) return;
    await Promise.all(botIds.map(id => this.loadWakes(id)));
  }

  /** A completed run lands in the list; only opened panels refetch. */
  private async refreshLoadedChecks(): Promise<void> {
    const botIds = Object.keys(this.checksByBot);
    if (!botIds.length) return;
    await Promise.all(botIds.map(id => this.loadChecks(id)));
  }

  /** Only a panel that has already loaded a queue refetches it. */
  private async refreshLoadedProposals(): Promise<void> {
    const botIds = Object.keys(this.proposalsByBot);
    if (!botIds.length) return;
    await Promise.all(
      botIds.map(id => this.loadMemoryProposals(id, this.memoryProposalStatus(id)))
    );
  }

  private async refreshLoadedContinuity(): Promise<void> {
    const botIds = Object.keys(this.continuityByBot);
    if (!botIds.length) return;
    await Promise.all(botIds.map(id => this.loadContinuity(id)));
  }

  async create(name?: string): Promise<BotRecord | null> {
    if (this.actionBusy) return null;
    this.actionBusy = 'create';
    try {
      const created = await createBotApi(name);
      await this.load();
      // Onboarding asks for the name in chat; the owner lands on that message.
      window.location.hash = `/chat/${encodeURIComponent(created.conversation_id)}`;
      toasts.success(`Bot “${created.name}” created. Finish onboarding in its conversation.`);
      return created;
    } catch (cause) {
      toasts.error(messageOf(cause, 'The bot could not be created.'));
      return null;
    } finally {
      this.actionBusy = '';
    }
  }

  async rename(id: string, name: string): Promise<boolean> {
    if (this.actionBusy) return false;
    const clean = name.trim();
    if (!clean) {
      toasts.error('A bot name cannot be empty.');
      return false;
    }
    this.actionBusy = id;
    try {
      await patchBot(id, { name: clean });
      await this.load();
      return true;
    } catch (cause) {
      toasts.error(messageOf(cause, 'The bot could not be renamed.'));
      return false;
    } finally {
      this.actionBusy = '';
    }
  }

  async pause(id: string): Promise<boolean> {
    return this.runAction(id, () => pauseBotApi(id), 'Bot paused.', 'The bot could not be paused.');
  }

  /**
   * Stop whatever the bot is running right now: a wake, or a scheduled task
   * run in the bot's chat. The bot is kept; only its current work ends.
   */
  async stop(id: string): Promise<boolean> {
    return this.runAction(
      id,
      () => stopBotApi(id),
      'The bot stopped what it was running.',
      'The bot could not stop what it was running.'
    );
  }

  /**
   * Persist a per-local-day allowance. The server owns the
   * 0..10,000,000,000 validation so its `invalid_budget` sentence reaches the
   * owner. A save never writes optimistically; the refreshed row is the only
   * source of truth, so a refusal leaves the previous value in place.
   */
  async setDailyBudget(id: string, budget: number): Promise<boolean> {
    return this.runAction(
      id,
      () => patchBot(id, { daily_token_budget: budget }),
      'Daily budget saved.',
      'The daily budget could not be saved.'
    );
  }

  /**
   * Wake pacing: persist the per-local-day wake ceiling. The 1..288 range is
   * checked here so an out-of-range draft costs no request; the server owns the
   * same rule and its `invalid_wake_cap` sentence wins if they ever differ. A
   * save never writes optimistically, so a refusal leaves the row's cap in
   * place and the panel restores its field from it.
   */
  async setWakeCap(id: string, cap: number): Promise<boolean> {
    if (this.actionBusy) return false;
    this.wakeCapError = { ...this.wakeCapError, [id]: '' };
    if (!Number.isInteger(cap) || cap < botWakeCapMin || cap > botWakeCapMax) {
      this.wakeCapError = { ...this.wakeCapError, [id]: BOT_WAKE_CAP_INVALID_MESSAGE };
      return false;
    }
    this.actionBusy = id;
    try {
      await patchBot(id, { wake_cap_per_day: cap });
      await this.load();
      toasts.success('Daily wake ceiling saved.');
      return true;
    } catch (cause) {
      const message = messageOf(cause, 'The daily wake ceiling could not be saved.');
      this.wakeCapError = { ...this.wakeCapError, [id]: message };
      toasts.error(message);
      return false;
    } finally {
      this.actionBusy = '';
    }
  }

  async tempIncrease(id: string, extra: number): Promise<boolean> {
    // The backend also returns the bot to active work when allowance returns.
    return this.runAction(
      id,
      () => tempIncreaseBotApi(id, extra),
      'Temporary increase applied until the next local day.',
      'The temporary increase could not be applied.'
    );
  }

  async resume(id: string): Promise<boolean> {
    return this.runAction(id, () => resumeBotApi(id), 'Bot resumed.', 'The bot could not be resumed.');
  }

  /**
   * Ask the server to wake the bot now. The route may coalesce the
   * request into the one open wake, so the refreshed row and history — not the
   * response — are the source of truth. A refusal (paused, out of budget, daily
   * cap) is a plain sentence from the server and leaves the list untouched.
   */
  async wakeBot(id: string, reason?: string): Promise<boolean> {
    if (this.actionBusy) return false;
    this.actionBusy = id;
    try {
      await wakeBotApi(id, reason);
      toasts.success('Wake requested');
      await this.load();
      if (this.wakeHistory[id] !== undefined) await this.loadWakes(id);
      return true;
    } catch (cause) {
      toasts.error(messageOf(cause, 'The bot could not be woken.'));
      return false;
    } finally {
      this.actionBusy = '';
    }
  }

  /**
   * Pause/resume or otherwise update a check. The bot owns the
   * script; the owner's patch is limited to the fields the route accepts. A
   * failed save leaves the previous list in place and shows the server's
   * sentence next to the check.
   */
  async patchCheck(botId: string, checkId: string, patch: BotCheckPatch): Promise<boolean> {
    return this.runCheckAction(
      botId,
      checkId,
      'save',
      () => patchBotCheckApi(botId, checkId, patch),
      'Check saved.',
      'The check could not be saved.'
    );
  }

  /** Delete a check and its runs, then refetch the list. */
  async deleteCheck(botId: string, checkId: string): Promise<boolean> {
    return this.runCheckAction(
      botId,
      checkId,
      'delete',
      () => deleteBotCheckApi(botId, checkId),
      'Check deleted.',
      'The check could not be deleted.'
    );
  }

  /**
   * Run a check now. The route answers 202 and the refreshed list —
   * not the response — carries the new run, so nothing is written optimistically.
   */
  async runCheck(botId: string, checkId: string): Promise<boolean> {
    return this.runCheckAction(
      botId,
      checkId,
      'run',
      () => runBotCheckApi(botId, checkId),
      'Check run requested.',
      'The check could not be started.'
    );
  }

  private async runCheckAction(
    botId: string,
    checkId: string,
    action: string,
    request: () => Promise<unknown>,
    done: string,
    failed: string
  ): Promise<boolean> {
    this.checkActionError = { ...this.checkActionError, [checkId]: '' };
    this.checkBusy = { ...this.checkBusy, [checkId]: action };
    try {
      await request();
      await this.loadChecks(botId);
      toasts.success(done);
      return true;
    } catch (cause) {
      const message = messageOf(cause, failed);
      this.checkActionError = { ...this.checkActionError, [checkId]: message };
      toasts.error(message);
      return false;
    } finally {
      const busy = { ...this.checkBusy };
      delete busy[checkId];
      this.checkBusy = busy;
    }
  }

  /**
   * Request a dream now. The route may coalesce the request into the
   * open wake, so the refreshed row and continuity payload are the source of
   * truth. A refusal (paused, retired, out of budget) is the server's sentence.
   */
  async dreamBot(id: string): Promise<boolean> {
    if (this.actionBusy) return false;
    this.actionBusy = id;
    try {
      await dreamBotApi(id);
      toasts.success('Dream requested');
      await this.load();
      if (this.continuityPanelActive(id)) await this.loadContinuity(id);
      return true;
    } catch (cause) {
      toasts.error(messageOf(cause, 'The dream could not be requested.'));
      return false;
    } finally {
      this.actionBusy = '';
    }
  }

  /**
   * Persist the local dream hour. The server owns the 0..23 rule, so
   * its `invalid_dream_hour` sentence is shown and the previous value stays.
   */
  async setDreamHour(id: string, hour: number): Promise<boolean> {
    if (this.actionBusy) return false;
    this.actionBusy = id;
    this.dreamHourError = { ...this.dreamHourError, [id]: '' };
    try {
      await patchBot(id, { dream_hour: hour });
      await this.load();
      toasts.success('Dream hour saved.');
      if (this.continuityPanelActive(id)) await this.loadContinuity(id);
      return true;
    } catch (cause) {
      const message = messageOf(cause, 'The dream hour could not be saved.');
      this.dreamHourError = { ...this.dreamHourError, [id]: message };
      toasts.error(message);
      return false;
    } finally {
      this.actionBusy = '';
    }
  }

  /** Update the read-only owner context channel without changing memory rows. */
  async setOwnerContextEnabled(id: string, enabled: boolean): Promise<boolean> {
    if (this.actionBusy) return false;
    this.actionBusy = id;
    try {
      await patchBot(id, { owner_context_enabled: enabled ? 1 : 0 });
      await this.load();
      toasts.success('Owner context ' + (enabled ? 'enabled' : 'disabled') + '.');
      return true;
    } catch (cause) {
      toasts.error(messageOf(cause, 'Owner context could not be updated.'));
      return false;
    } finally {
      this.actionBusy = '';
    }
  }

  /**
   * Persist the explicit provider pair. The server owns the both-or-
   * neither and connection-exists rules, so its `invalid_model_binding` or
   * `connection_not_found` sentence reaches the owner. A refused save leaves
   * the previous binding in place.
   */
  async setModel(id: string, connectionId: string, modelId: string): Promise<boolean> {
    if (this.actionBusy) return false;
    const connection = connectionId.trim();
    const model = modelId.trim();
    this.modelError = { ...this.modelError, [id]: '' };
    if (!connection || !model) {
      this.modelError = {
        ...this.modelError,
        [id]: 'Choose a connection and a model. The pair is saved together.'
      };
      return false;
    }
    this.actionBusy = id;
    try {
      await patchBot(id, { model_connection_id: connection, model_id: model });
      await this.load();
      toasts.success('Model binding saved.');
      return true;
    } catch (cause) {
      const message = messageOf(cause, 'The model binding could not be saved.');
      this.modelError = { ...this.modelError, [id]: message };
      toasts.error(message);
      return false;
    } finally {
      this.actionBusy = '';
    }
  }

  async retire(id: string): Promise<boolean> {
    return this.runAction(
      id,
      () => retireBotApi(id),
      'Bot retired. Its conversation and memory are kept.',
      'The bot could not be retired.'
    );
  }

  async reenlist(id: string): Promise<boolean> {
    return this.runAction(id, () => reenlistBotApi(id), 'Bot re-enlisted.', 'The bot could not be re-enlisted.');
  }

  async deleteBot(id: string): Promise<boolean> {
    return this.runAction(
      id,
      () => deleteBotApi(id),
      'Bot deleted permanently.',
      'The bot could not be deleted.'
    );
  }

  private async runAction(
    id: string,
    action: () => Promise<unknown>,
    done: string,
    failed: string
  ): Promise<boolean> {
    // One lifecycle request at a time: a second action must not clobber the
    // busy marker or re-enable the first action's controls.
    if (this.actionBusy) return false;
    this.actionBusy = id;
    try {
      await action();
      await this.load();
      toasts.success(done);
      return true;
    } catch (cause) {
      // No optimistic row survives a refusal: the previous list stays intact.
      toasts.error(messageOf(cause, failed));
      return false;
    } finally {
      this.actionBusy = '';
    }
  }
}

export const botsState = new BotsState();
