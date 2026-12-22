// The companion that follows one bot.
//
// The binding is local: the sprite sheet belongs to the owner, not to the
// server, and a pet carries no shared state. The server only ever sees the
// messages the pet reads, and those are ordinary conversation messages.

import { startRun, type BotRecord, type Run } from '../api';
import { toasts } from '../toasts.svelte';
import { DEFAULT_PET_SPRITE_ID } from './pet-library.svelte';

export type PetBinding = {
  botId: string;
  spriteId: string;
  /** The pet's top-left corner in the viewport, in pixels. */
  x: number;
  y: number;
  /** False until the pet has been placed on screen for the first time. */
  placed: boolean;
  expanded: boolean;
};

export type PetBubble = {
  botId: string;
  messageId: string;
  text: string;
};

/**
 * A message from the bot that the owner has not dealt with yet.
 *
 * The pet keeps them so the bell can count them and the owner can open them
 * one at a time. They live in the browser: a pet carries no shared state and
 * the server never learns what the owner has read.
 */
export type PetAlert = {
  botId: string;
  messageId: string;
  text: string;
  createdAtMs: number;
};

/** How long a message stays over the pet's head before it fades. */
export const PET_BUBBLE_MS = 6000;
/** How long the fade itself takes. */
export const PET_BUBBLE_FADE_MS = 1200;
/** The longest a bubble may be. A pet says a little, not a paragraph. */
export const PET_SNIPPET_CHARS = 90;
/** The size of the expanded pet, in pixels. */
export const PET_SIZE = 72;
/** How many waiting messages a pet keeps. Older ones fall off the stack. */
export const PET_ALERT_LIMIT = 20;
/** The longest a waiting message may be. A notification is a glance. */
export const PET_ALERT_CHARS = 90;
/** How often a visible pet checks what its bot said. */
export const PET_POLL_MS = 6000;
/** How often a pet checks again while its bot is working. */
export const PET_BUSY_POLL_MS = 2000;

const PET_STORAGE_KEY = 'eggui.pets';
/**
 * The pet may sit at the very top of the screen.
 *
 * The bubble that says over the pet's head moves under the pet when there is
 * no room for it above, so the pet itself is not kept below the top bar.
 */
const PET_MIN_Y = 0;

function clamp(value: number, min: number, max: number): number {
  return Math.min(Math.max(value, min), Math.max(min, max));
}

/**
 * The short form of a message a pet says out loud.
 *
 * A pet is a glance, not a reader: the words are cut at a word boundary and
 * never run past one line of speech.
 */
export function petSnippet(text: string, max = PET_SNIPPET_CHARS): string {
  const clean = text.replace(/\s+/g, ' ').trim();
  if (!clean) return '';
  if (clean.length <= max) return clean;
  const cut = clean.slice(0, max);
  const space = cut.lastIndexOf(' ');
  const body = space > max * 0.6 ? cut.slice(0, space) : cut;
  return `${body.replace(/[\s,.;:!?-]+$/, '')}…`;
}

class PetState {
  bindings = $state<Record<string, PetBinding>>({});
  bubbles = $state<Record<string, PetBubble>>({});
  /** The bot messages the owner has not dealt with yet, oldest first. */
  alerts = $state<Record<string, PetAlert[]>>({});
  /** Counts workspace changes so a pet can look up the moment a bot speaks. */
  workspaceTick = $state(0);
  /** Counts the messages the pet has noticed, so a window can refresh. */
  messageTick = $state(0);
  /** The bots whose conversation has a run in flight. */
  working = $state<Record<string, boolean>>({});
  /**
   * The status of the last run of each bot.
   *
   * The pet keeps it so it can say that a run failed: a pet that only knows
   * that a run ended would look the same whether the work succeeded or not.
   */
  runStatus = $state<Record<string, Run['status']>>({});
  /** The newest message each pet has already shown, so it never repeats itself. */
  private seen = new Map<string, string>();
  /** The pets that have taken a first look, and so know what is old news. */
  private watching = new Set<string>();
  private timers = new Map<string, ReturnType<typeof setTimeout>>();
  private persistTimer: ReturnType<typeof setTimeout> | undefined;
  private loaded = false;

  /** Read the saved pets. The first read wins; later calls do nothing. */
  init(): void {
    if (this.loaded) return;
    this.loaded = true;
    try {
      const raw = localStorage.getItem(PET_STORAGE_KEY);
      if (!raw) return;
      const parsed = JSON.parse(raw) as Record<string, PetBinding>;
      for (const [botId, binding] of Object.entries(parsed)) {
        if (!binding || typeof binding.spriteId !== 'string') continue;
        this.bindings[botId] = {
          botId,
          spriteId: binding.spriteId,
          x: Number(binding.x) || 0,
          y: Number(binding.y) || 0,
          placed: binding.placed === true,
          expanded: binding.expanded === true
        };
      }
    } catch {
      // A corrupt pet file is ignored; the pets come back as new ones.
    }
  }

  private persist(): void {
    try {
      localStorage.setItem(PET_STORAGE_KEY, JSON.stringify(this.bindings));
    } catch {
      // The pet stays in memory when storage is unavailable.
    }
  }

  /** Writes are coalesced: a drag must not write the file on every frame. */
  private persistSoon(): void {
    if (this.persistTimer) clearTimeout(this.persistTimer);
    this.persistTimer = setTimeout(() => {
      this.persistTimer = undefined;
      this.persist();
    }, 200);
  }

  /** Write the saved pets now, so a drag that ends is kept. */
  flush(): void {
    if (this.persistTimer) {
      clearTimeout(this.persistTimer);
      this.persistTimer = undefined;
    }
    this.persist();
  }

  /** The binding for a bot, whether or not it has one yet. */
  binding(botId: string): PetBinding {
    return this.bindings[botId] ?? {
      botId,
      spriteId: DEFAULT_PET_SPRITE_ID,
      x: 0,
      y: 0,
      placed: false,
      expanded: false
    };
  }

  /** Give a bot a pet if it has none. */
  ensure(botId: string): PetBinding {
    if (!this.bindings[botId]) {
      this.bindings[botId] = {
        botId,
        spriteId: DEFAULT_PET_SPRITE_ID,
        x: 0,
        y: 0,
        placed: false,
        expanded: false
      };
      this.persist();
    }
    // Read it back rather than keeping the object that was written: the
    // stored copy is the one the state owns, and only that one is reactive.
    return this.bindings[botId];
  }

  /**
   * Give the bot a different pet.
   *
   * The pet is the owner's, so the choice is kept beside the rest of the
   * pet's state and nowhere else.
   */
  setSprite(botId: string, spriteId: string): void {
    const binding = this.ensure(botId);
    binding.spriteId = spriteId;
    this.persist();
  }

  expand(botId: string): void {
    const binding = this.ensure(botId);
    if (binding.expanded) return;
    binding.expanded = true;
    this.persist();
  }

  minimize(botId: string): void {
    const binding = this.ensure(botId);
    if (!binding.expanded) return;
    binding.expanded = false;
    this.clearBubble(botId);
    this.persist();
  }

  toggle(botId: string): void {
    if (this.binding(botId).expanded) this.minimize(botId);
    else this.expand(botId);
  }

  /** Move a pet, keeping it on screen. */
  move(botId: string, x: number, y: number): void {
    const binding = this.ensure(botId);
    const width = typeof window === 'undefined' ? PET_SIZE : window.innerWidth;
    const height = typeof window === 'undefined' ? PET_SIZE : window.innerHeight;
    binding.x = clamp(Math.round(x), 0, Math.max(0, width - PET_SIZE));
    binding.y = clamp(Math.round(y), PET_MIN_Y, Math.max(PET_MIN_Y, height - PET_SIZE));
    binding.placed = true;
    this.persistSoon();
  }

  /** The newest message this pet has already shown. */
  seenMessage(botId: string): string | undefined {
    return this.seen.get(botId);
  }

  /**
   * True while the bot's conversation has a run in flight.
   *
   * The pet is the glance that says the bot is working, so the owner does
   * not have to open the chat to find out.
   */
  isWorking(botId: string): boolean {
    return this.working[botId] === true;
  }

  /** Say whether the bot is working. */
  setWorking(botId: string, working: boolean): void {
    if (working) this.working[botId] = true;
    else delete this.working[botId];
  }

  /** Record how the last run of a bot ended. */
  setRunStatus(botId: string, status: Run['status'] | null): void {
    if (status) this.runStatus[botId] = status;
    else delete this.runStatus[botId];
  }

  /** True when the last run of a bot failed. */
  runFailed(botId: string): boolean {
    return this.runStatus[botId] === 'failed';
  }

  /** Record a message without showing it: it is the baseline, not news. */
  noteMessage(botId: string, messageId: string): void {
    this.seen.set(botId, messageId);
  }

  /** True once the pet has taken its first look at a conversation. */
  isWatching(botId: string): boolean {
    return this.watching.has(botId);
  }

  /** Mark the pet as looking; what it sees now is the baseline. */
  beginWatching(botId: string): void {
    this.watching.add(botId);
  }

  /** Raise a message over the pet's head. */
  showBubble(botId: string, messageId: string, text: string): void {
    const snippet = petSnippet(text);
    if (!snippet) return;
    this.seen.set(botId, messageId);
    this.bubbles[botId] = { botId, messageId, text: snippet };
    // A window over the pet reads this counter: it refreshes when the bot
    // speaks rather than asking the server on a timer of its own.
    this.messageTick += 1;
    const timer = this.timers.get(botId);
    if (timer) clearTimeout(timer);
    this.timers.set(
      botId,
      setTimeout(() => {
        this.timers.delete(botId);
        delete this.bubbles[botId];
      }, PET_BUBBLE_MS + PET_BUBBLE_FADE_MS)
    );
  }

  clearBubble(botId: string): void {
    const timer = this.timers.get(botId);
    if (timer) {
      clearTimeout(timer);
      this.timers.delete(botId);
    }
    delete this.bubbles[botId];
  }

  /** The waiting messages of a pet, oldest first. */
  alertsFor(botId: string): PetAlert[] {
    return this.alerts[botId] ?? [];
  }

  /**
   * Note a message from the bot that the owner has not dealt with.
   *
   * The pet keeps what it has not shown yet: the bell counts them, and the
   * owner opens them one at a time. The list is bounded, because a pet that
   * kept every message would be a second inbox.
   */
  pushAlert(botId: string, messageId: string, text: string, createdAtMs: number): void {
    const snippet = petSnippet(text, PET_ALERT_CHARS);
    if (!snippet) return;
    const waiting = this.alerts[botId] ?? [];
    if (waiting.some(alert => alert.messageId === messageId)) return;
    const next = [...waiting, { botId, messageId, text: snippet, createdAtMs }];
    this.alerts[botId] = next.slice(-PET_ALERT_LIMIT);
  }

  /** The owner dealt with one message: it stops waiting. */
  dismissAlert(botId: string, messageId: string): void {
    const waiting = this.alerts[botId];
    if (!waiting) return;
    const next = waiting.filter(alert => alert.messageId !== messageId);
    if (next.length) this.alerts[botId] = next;
    else delete this.alerts[botId];
  }

  /** The owner read the conversation: nothing is waiting any more. */
  clearAlerts(botId: string): void {
    delete this.alerts[botId];
  }

  /** Forget a pet: the bot it followed is gone. */
  forget(botId: string): void {
    delete this.bindings[botId];
    delete this.bubbles[botId];
    delete this.alerts[botId];
    delete this.working[botId];
    delete this.runStatus[botId];
    this.seen.delete(botId);
    this.watching.delete(botId);
    const timer = this.timers.get(botId);
    if (timer) {
      clearTimeout(timer);
      this.timers.delete(botId);
    }
    this.persist();
  }

  /** Drop session runtime on sign-out; saved placements stay local. */
  reset(): void {
    for (const timer of this.timers.values()) clearTimeout(timer);
    this.timers.clear();
    if (this.persistTimer) {
      clearTimeout(this.persistTimer);
      this.persistTimer = undefined;
    }
    this.bubbles = {};
    this.alerts = {};
    this.working = {};
    this.runStatus = {};
    this.seen.clear();
    this.watching.clear();
    this.workspaceTick = 0;
    this.messageTick = 0;
  }

  /** A workspace change may mean the bot just spoke. */
  notifyWorkspaceChanged(): void {
    this.workspaceTick += 1;
  }

  /**
   * Send a message to the bot from its pet.
   *
   * The pet writes into the bot's own conversation, so the answer lands where
   * the owner would read it. The bot's own model wins; the caller's model is
   * the fallback for a bot that has not chosen one yet.
   */
  async send(
    bot: BotRecord,
    text: string,
    fallback: { connectionId: string; modelId: string }
  ): Promise<boolean> {
    const content = text.trim();
    if (!content) return false;
    const connectionId = bot.model_connection_id || fallback.connectionId;
    const modelId = bot.model_id || fallback.modelId;
    if (!connectionId || !modelId) {
      toasts.info('This bot has no model yet. Choose one in Settings first.');
      return false;
    }
    try {
      await startRun(bot.conversation_id, {
        user_content: content,
        model_connection_id: connectionId,
        model_id: modelId
      });
      return true;
    } catch (cause) {
      toasts.error(cause instanceof Error ? cause.message : 'The message could not be sent.');
      return false;
    }
  }
}

export const petState = new PetState();
