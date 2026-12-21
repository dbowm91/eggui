<script lang="ts">
  import { ContextMenu } from 'bits-ui';
  import { ArrowUp, Bell, EyeOff, MessageSquarePlus, MessagesSquare, Palette } from '@lucide/svelte';
  import { onMount, tick, untrack } from 'svelte';
  import { conversationMessages, type BotRecord, type ConversationMessage } from '../../api';
  import { app } from '../../app-state.svelte';
  import { petState, PET_SIZE } from '../../pets/pet-state.svelte';
  import {
    petLayout,
    PET_ALERT_LIST_HEIGHT,
    PET_ALERT_STACK_HEIGHT,
    PET_ICON_DOCK_HEIGHT,
    PET_INPUT_HEIGHT,
    PET_PICKER_HEIGHT,
    PET_WINDOW_HEIGHT
  } from '../../pets/pet-layout';
  import { petLibrary, petSprite } from '../../pets/pet-library.svelte';
  import type { PetAnimation } from '../../pets/pet-format';
  import PetAlerts from './PetAlerts.svelte';
  import PetChat from './PetChat.svelte';
  import PetPicker from './PetPicker.svelte';
  import PetSprite from './PetSprite.svelte';

  let { bot }: { bot: BotRecord } = $props();

  const binding = $derived(petState.binding(bot.id));
  const sprite = $derived(petSprite(binding.spriteId));
  const bubble = $derived(petState.bubbles[bot.id]);
  const alerts = $derived(petState.alerts[bot.id] ?? []);
  /** True while the bot's conversation has a run in flight. */
  const working = $derived(petState.isWorking(bot.id));

  /** The dock shows the composer while the owner is writing. */
  let composing = $state(false);
  /** The window of the bot's chat. */
  let chatOpen = $state(false);
  /** The stack of notifications. */
  let alertsOpen = $state(false);
  /** The list of pets the owner can choose from. */
  let petsOpen = $state(false);
  /** The stack is folded until the owner opens it. */
  let alertsExpanded = $state(false);
  let hovered = $state(false);
  let draft = $state('');
  let container = $state<HTMLDivElement | null>(null);
  let composerInput = $state<HTMLInputElement | null>(null);
  /** The bubble that says over the pet's head. */
  let bubbleEl = $state<HTMLElement | null>(null);
  /** How tall the bubble is, so the panels know which side of the pet it fits on. */
  let bubbleHeight = $state(0);
  let drag = $state<{ pointerId: number; offsetX: number; offsetY: number; lastX: number } | null>(null);
  /** Which way the pet is being pulled, so it runs that way while it moves. */
  let dragDirection = $state<-1 | 0 | 1>(0);
  /** The turns of the bot's chat that the window shows. */
  let messages = $state<ConversationMessage[]>([]);
  let loading = $state(false);
  /** True when the last attempt to load the turns failed. */
  let failed = $state(false);
  let pending = 0;

  /**
   * What the pet is doing.
   *
   * The sheet has a row for each of these, so the state of the pet and the
   * art that shows it are the same thing: a pet whose run failed says so, a
   * pet being dragged runs the way it is being pulled, a pet with an answer
   * to hand shows it, a pet whose bot is working runs, and a pet with
   * something waiting looks up.
   */
  const animation = $derived.by((): PetAnimation => {
    if (petState.runFailed(bot.id)) return 'failed';
    if (dragDirection < 0) return 'running-left';
    if (dragDirection > 0) return 'running-right';
    if (bubble) return 'review';
    if (working) return 'running';
    if (alerts.length) return 'waiting';
    return 'idle';
  });

  /**
   * The size of the screen the pet is on.
   *
   * The panels are placed against the edges of the screen, so a window that
   * is resized has to place them again.
   */
  let viewport = $state({
    width: typeof window === 'undefined' ? 1280 : window.innerWidth,
    height: typeof window === 'undefined' ? 800 : window.innerHeight
  });

  /**
   * The pet is anchored to the side it is nearest, so its dock and its window
   * never leave the screen.
   */
  const anchor = $derived.by(() => {
    const centre = binding.x + PET_SIZE / 2;
    // The reach is the widest panel: the window of the bot's chat.
    const reach = 300;
    if (centre + reach > viewport.width) return 'is-anchored-right';
    if (centre - reach < 0) return 'is-anchored-left';
    return '';
  });

  /**
   * The dock holds the input box while the owner is writing, and the row of
   * icons the rest of the time.
   */
  const dockHeight = $derived(composing || chatOpen ? PET_INPUT_HEIGHT : PET_ICON_DOCK_HEIGHT);

  /**
   * The height of the open window: the chat of the bot, or the stack of
   * notifications, folded or spread out.
   */
  const windowHeight = $derived.by(() => {
    if (chatOpen) return PET_WINDOW_HEIGHT;
    if (petsOpen) return PET_PICKER_HEIGHT;
    if (!alertsOpen) return 0;
    if (!alertsExpanded) return PET_ALERT_STACK_HEIGHT;
    return Math.min(PET_ALERT_LIST_HEIGHT, 24 + alerts.length * 56);
  });

  /**
   * Where the window and the dock sit.
   *
   * The messages go over the pet and the input box under it. When the pet is
   * too high for that, the messages go under the pet, above the input box.
   */
  const layout = $derived(
    petLayout({
      petTop: binding.y,
      petSize: PET_SIZE,
      viewportHeight: viewport.height,
      dockHeight,
      windowHeight,
      bubbleHeight
    })
  );

  /**
   * The bubble says over the pet's head when there is room for it there, and
   * under the pet when the pet is at the top of the screen.
   *
   * How much room there is depends on how much the bubble says, so the
   * bubble is measured rather than guessed.
   */
  $effect(() => {
    const el = bubbleEl;
    if (!el) {
      bubbleHeight = 0;
      return;
    }
    const measure = () => {
      bubbleHeight = el.offsetHeight;
    };
    measure();
    if (typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  });

  /** The bubble hangs from the top of the pet or from the bottom of it. */
  const bubbleStyle = $derived(
    layout.bubbleAnchor === 'top'
      ? `bottom: calc(100% + ${layout.bubbleGap}px);`
      : `top: calc(100% + ${layout.bubbleGap}px);`
  );

  /** The window hangs from the top of the pet or from the bottom of it. */
  const windowStyle = $derived(
    layout.windowAnchor === 'bottom'
      ? `bottom: calc(100% + ${layout.windowOffset}px); height: ${layout.windowHeight}px;`
      : `top: calc(100% + ${layout.windowOffset}px); height: ${layout.windowHeight}px;`
  );

  /**
   * The dock is there while the owner is near the pet, and while one of the
   * panels is open: the bell that opened a panel is how the owner closes it.
   */
  const docked = $derived(hovered || composing || alertsOpen || chatOpen || petsOpen);

  /** The bell says how much is waiting, in the words a reader expects. */
  const alertLabel = $derived(
    `${alerts.length} ${alerts.length === 1 ? 'alert' : 'alerts'} from ${bot.name}`
  );

  // A pet that was never placed starts at the bottom right, where it does not
  // cover the conversation. The pet is only mounted while it is expanded, so
  // this runs once and the place is kept.
  onMount(() => {
    if (!binding.placed) {
      petState.move(bot.id, viewport.width - PET_SIZE - 24, viewport.height - PET_SIZE - 84);
    }
    const onResize = () => {
      viewport = { width: window.innerWidth, height: window.innerHeight };
    };
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  });

  /**
   * A click away from the pet folds the dock back to its icons and closes the
   * window. The notification stack keeps its place: the bell is what closes
   * it, and the bell lives in the dock.
   */
  function onDocumentPointerDown(event: PointerEvent) {
    if (event.button !== 0) return;
    const target = event.target as Node | null;
    if (target && container?.contains(target)) return;
    composing = false;
    chatOpen = false;
    alertsExpanded = false;
    petsOpen = false;
  }

  onMount(() => {
    document.addEventListener('pointerdown', onDocumentPointerDown, true);
    document.addEventListener('keydown', onDocumentKeyDown);
    return () => {
      document.removeEventListener('pointerdown', onDocumentPointerDown, true);
      document.removeEventListener('keydown', onDocumentKeyDown);
    };
  });

  /**
   * The turns the window shows. A window is a glance, not an archive: the
   * owner reads the last few turns beside the pet.
   */
  const WINDOW_MESSAGES = 40;

  /** How often the window looks for a turn that arrived without a bubble. */
  const WINDOW_REFRESH_MS = 4000;

  /** The prefix of the id of a turn the owner has just sent. */
  const PENDING_ID = 'pending-';

  /**
   * True when two lists of turns show the same thing.
   *
   * A refresh that changes nothing must not write a new list: a new list is
   * a new scroll position, and the owner would lose their place in the
   * conversation every few seconds.
   */
  function sameTurns(left: ConversationMessage[], right: ConversationMessage[]): boolean {
    return (
      left.length === right.length &&
      left.every((message, index) => {
        const other = right[index];
        return other.id === message.id && other.text === message.text;
      })
    );
  }

  /**
   * The turns the window shows, with the owner's own turn still on its way
   * kept at the end.
   *
   * The server may not have stored the owner's turn yet, so a refresh that
   * dropped it would make the owner's message blink out of the window.
   */
  function withPending(
    fetched: ConversationMessage[],
    shown: ConversationMessage[]
  ): ConversationMessage[] {
    const stored = new Set(fetched.map(message => message.id));
    const carried = new Set(
      shown
        .filter(message => !message.id.startsWith(PENDING_ID))
        .map(message => message.id)
    );
    // The server stores the owner's turn under its own id. Once that row is
    // in a fetch, the pending row is replaced by it: matching the two by id
    // would leave both the pending turn and the stored turn in the window.
    // An older fetched row with the same text is not this turn: match only a
    // newly arrived user row created around the time the pending row was.
    const arrived = fetched.filter(
      message => message.role === 'user' && !carried.has(message.id)
    );
    const waiting: ConversationMessage[] = [];
    for (const message of shown) {
      if (!message.id.startsWith(PENDING_ID) || stored.has(message.id)) continue;
      const match = arrived.findIndex(candidate =>
        candidate.role === message.role &&
        candidate.text === message.text &&
        Math.abs(candidate.created_at_ms - message.created_at_ms) <= 30_000
      );
      if (match >= 0) {
        arrived.splice(match, 1);
        continue;
      }
      waiting.push(message);
    }
    return waiting.length ? [...fetched, ...waiting] : fetched;
  }

  async function loadMessages() {
    // The read of the turns is untracked on purpose. The effect that calls
    // this must depend on the bot speaking, not on the turns it just
    // fetched: a tracked read makes every fetch start the next one, and
    // the window then asks the server for the same transcript two hundred
    // times a second until the owner gives up on it.
    const shown = untrack(() => messages);
    // The window keeps the turns it already shows while it asks for the
    // newest ones: a refresh that blanks the conversation reads as a broken
    // window.
    if (!shown.length) loading = true;
    try {
      const fetched = await conversationMessages(bot.conversation_id, WINDOW_MESSAGES);
      failed = false;
      const next = withPending(fetched, shown);
      if (sameTurns(next, shown)) return;
      messages = next;
    } catch {
      // A server that cannot be reached leaves the window as it was, and the
      // window says so. An empty window that claims there is nothing to read
      // is a lie: the owner has to be able to tell "the bot has said nothing"
      // from "the turns could not be fetched".
      failed = true;
    } finally {
      loading = false;
    }
  }

  // The pet already knows when the bot spoke, so the window refreshes then
  // rather than asking the server on a timer of its own.
  $effect(() => {
    petState.messageTick;
    if (!chatOpen) return;
    void loadMessages();
  });

  // A turn can also arrive without a bubble: a scheduled run, a question
  // answered somewhere else. The window looks for itself now and then, so
  // those turns show up as well.
  $effect(() => {
    if (!chatOpen) return;
    const timer = setInterval(() => void loadMessages(), WINDOW_REFRESH_MS);
    return () => clearInterval(timer);
  });

  function onPointerDown(event: PointerEvent) {
    if (drag) return;
    // A pointer without a button is a primary press.
    if (typeof event.button === 'number' && event.button !== 0) return;
    const target = event.currentTarget as HTMLElement;
    const rect = target.getBoundingClientRect();
    // The capture keeps the drag alive when the pointer leaves the sprite.
    try {
      target.setPointerCapture?.(event.pointerId);
    } catch {
      // A browser that refuses the capture still lets the drag run.
    }
    drag = {
      pointerId: event.pointerId,
      offsetX: event.clientX - rect.left,
      offsetY: event.clientY - rect.top,
      lastX: event.clientX
    };
    event.preventDefault();
  }

  function onPointerMove(event: PointerEvent) {
    if (!drag || drag.pointerId !== event.pointerId) return;
    // The pet runs the way it is being pulled.
    dragDirection = event.clientX < drag.lastX ? -1 : event.clientX > drag.lastX ? 1 : 0;
    drag.lastX = event.clientX;
    petState.move(bot.id, event.clientX - drag.offsetX, event.clientY - drag.offsetY);
  }

  function onPointerUp(event: PointerEvent) {
    if (!drag || drag.pointerId !== event.pointerId) return;
    drag = null;
    dragDirection = 0;
    petState.flush();
  }

  function onKeyDown(event: KeyboardEvent) {
    const step = event.shiftKey ? 16 : 8;
    const moves: Record<string, [number, number]> = {
      ArrowLeft: [-step, 0],
      ArrowRight: [step, 0],
      ArrowUp: [0, -step],
      ArrowDown: [0, step]
    };
    const move = moves[event.key];
    if (!move) return;
    event.preventDefault();
    petState.move(bot.id, binding.x + move[0], binding.y + move[1]);
    petState.flush();
  }

  /**
   * Escape puts the pet back the way the owner found it: the dock folds to
   * its icons and the windows close.
   *
   * The listener is on the document rather than on the pet, because the pet
   * is a group of controls rather than one focusable element, and the key
   * belongs to whichever of them the owner is using.
   */
  function onDocumentKeyDown(event: KeyboardEvent) {
    if (event.key !== 'Escape') return;
    const active = document.activeElement;
    if (!(active instanceof Node) || !container?.contains(active)) return;
    composing = false;
    chatOpen = false;
    alertsExpanded = false;
    petsOpen = false;
  }

  function onFocusOut(event: FocusEvent) {
    const next = event.relatedTarget;
    // A focus that was simply lost is not a click away. The dock swaps its
    // own buttons for the composer, and that swap takes the focus with it:
    // the composer must survive the button that opened it.
    if (!next) return;
    if (next instanceof Node && container?.contains(next)) return;
    composing = false;
  }

  /** The owner writes to the bot: the dock grows into the composer. */
  async function openComposer() {
    composing = true;
    chatOpen = false;
    alertsOpen = false;
    alertsExpanded = false;
    // The button that opened the composer is gone by now, so the field takes
    // the focus itself.
    await tick();
    composerInput?.focus();
  }

  /**
   * The chat window is the conversation itself: opening it means the owner
   * has read what was waiting, so the notifications go away with it.
   */
  function toggleChat() {
    chatOpen = !chatOpen;
    if (chatOpen) {
      petState.clearAlerts(bot.id);
      petState.clearBubble(bot.id);
      alertsOpen = false;
      alertsExpanded = false;
      petsOpen = false;
    }
    composing = false;
  }

  /** The bell is the one panel that keeps its place until it is closed. */
  function toggleAlerts() {
    alertsOpen = !alertsOpen;
    if (alertsOpen) {
      chatOpen = false;
      alertsExpanded = false;
      petsOpen = false;
    }
    composing = false;
  }

  /**
   * The list of pets, or the pet the bot has.
   *
   * The menu is where the pet is set up, so the list of pets hangs from the
   * same place the window of the chat does.
   */
  function togglePets() {
    petsOpen = !petsOpen;
    if (petsOpen) {
      chatOpen = false;
      alertsOpen = false;
      alertsExpanded = false;
      // The pets the owner brought live on the server, so the list is read
      // when it is opened rather than kept in step with the app.
      void petLibrary.load();
    }
    composing = false;
  }

  /** The owner picked a pet for this bot. */
  function choosePet(spriteId: string) {
    petState.setSprite(bot.id, spriteId);
    petsOpen = false;
  }

  async function send() {
    const text = draft.trim();
    if (!text) return;
    const sent = await petState.send(bot, text, {
      connectionId: app.selectedConnectionId,
      modelId: app.selectedModelId
    });
    if (!sent) return;
    draft = '';
    // The bot has the message now, so it is working: the pet says so at
    // once, rather than at the next look.
    petState.setWorking(bot.id, true);
    // The owner's own turn is shown at once: the window is a conversation,
    // and a question that has not appeared yet reads as a broken window.
    pending += 1;
    messages = [
      ...messages,
      { id: `${PENDING_ID}${pending}`, role: 'user', text, created_at_ms: Date.now() }
    ];
  }
</script>

<div
  class="pet {anchor}"
  class:is-docked={docked}
  bind:this={container}
  style="left: {binding.x}px; top: {binding.y}px;"
  data-pet-id={bot.id}
  role="group"
  aria-label="{bot.name}'s pet"
  onpointerenter={() => (hovered = true)}
  onpointerleave={() => (hovered = false)}
  onfocusin={() => (hovered = true)}
  onfocusout={onFocusOut}
>
  {#if !chatOpen && !alertsOpen}
    {#if bubble}
      <button
        class="pet-bubble"
        type="button"
        bind:this={bubbleEl}
        style={bubbleStyle}
        title="Open this message in {bot.name}'s chat"
        onclick={() => app.openMessage(bot.conversation_id, bubble.messageId)}
      >
        {bubble.text}
      </button>
    {:else if working}
      <!-- The bot is working. The pet says so over its own head, so the
           owner knows the answer is on its way without opening the chat. -->
      <div
        class="pet-bubble pet-bubble--working"
        role="status"
        bind:this={bubbleEl}
        style={bubbleStyle}
        aria-label="{bot.name} is working"
      >
        <span class="pet-thinking-dot"></span>
        <span class="pet-thinking-dot"></span>
        <span class="pet-thinking-dot"></span>
      </div>
    {/if}
  {/if}

  <ContextMenu.Root>
    <ContextMenu.Trigger class="pet-figure">
      <button
        class="pet-sprite-button"
        type="button"
        aria-label="{bot.name}'s pet. Drag it, or use the arrow keys to move it."
        onpointerdown={onPointerDown}
        onpointermove={onPointerMove}
        onpointerup={onPointerUp}
        onpointercancel={onPointerUp}
        onkeydown={onKeyDown}
      >
        {#if sprite}
          <PetSprite {sprite} {animation} size={PET_SIZE} />
        {/if}
      </button>
    </ContextMenu.Trigger>
    <ContextMenu.Portal>
      <ContextMenu.Content class="menu-content" sideOffset={6}>
        <ContextMenu.Item class="menu-item" onclick={togglePets}>
          <Palette class="icon-sm" aria-hidden="true" /> Choose a pet
        </ContextMenu.Item>
        <ContextMenu.Item class="menu-item" onclick={() => petState.minimize(bot.id)}>
          <EyeOff class="icon-sm" aria-hidden="true" /> Hide the pet
        </ContextMenu.Item>
      </ContextMenu.Content>
    </ContextMenu.Portal>
  </ContextMenu.Root>

  {#if chatOpen}
    <div class="pet-window pet-chat" style={windowStyle}>
      <PetChat {bot} {messages} {loading} {working} {failed} onretry={() => void loadMessages()} />
    </div>
  {:else if alertsOpen}
    <div class="pet-window pet-alerts" style={windowStyle}>
      <PetAlerts {bot} {alerts} expanded={alertsExpanded} onexpand={() => (alertsExpanded = true)} />
    </div>
  {:else if petsOpen}
    <div class="pet-window pet-picker-window" style={windowStyle}>
      <PetPicker current={binding.spriteId} onchoose={choosePet} />
    </div>
  {/if}

  <div class="pet-dock" style="top: {layout.dockTop}px;">
    {#if composing || chatOpen}
      <form
        class="pet-composer"
        onsubmit={(event: SubmitEvent) => {
          event.preventDefault();
          void send();
        }}
      >
        <input
          class="input pet-composer-input"
          bind:this={composerInput}
          bind:value={draft}
          maxlength="2000"
          placeholder="Message {bot.name}"
          aria-label="Message {bot.name}"
        />
        <button class="btn btn--primary btn--sm pet-composer-send" type="submit" aria-label="Send message">
          <ArrowUp class="icon-sm" aria-hidden="true" />
        </button>
      </form>
    {:else}
      <div class="pet-actions">
        <button
          class="pet-action"
          type="button"
          aria-label="Write to {bot.name}"
          title="Write to {bot.name}"
          onclick={openComposer}
        >
          <MessageSquarePlus class="icon-sm" aria-hidden="true" />
        </button>
        {#if alerts.length || alertsOpen}
          <button
            class="pet-action pet-action--alert"
            type="button"
            aria-label={alertLabel}
            title={alertLabel}
            onclick={toggleAlerts}
          >
            <Bell class="icon-sm" aria-hidden="true" />
            {#if alerts.length}
              <span class="pet-action-count">{alerts.length}</span>
            {/if}
          </button>
        {/if}
        <button
          class="pet-action"
          type="button"
          aria-label="Open the chat with {bot.name}"
          title="Open the chat with {bot.name}"
          onclick={toggleChat}
        >
          <MessagesSquare class="icon-sm" aria-hidden="true" />
        </button>
      </div>
    {/if}
  </div>
</div>
