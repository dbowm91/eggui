<script lang="ts">
  import { ContextMenu } from 'bits-ui';
  import { ArrowUp, Bell, EyeOff, MessageSquarePlus, MessagesSquare } from '@lucide/svelte';
  import { onMount, tick } from 'svelte';
  import type { BotRecord } from '../../api';
  import { app } from '../../app-state.svelte';
  import { petState, PET_DOCK_HEIGHT, PET_SIZE, PET_WINDOW_HEIGHT } from '../../pets/pet-state.svelte';
  import { petSprite, PET_BLINK_FRAME, PET_TALK_FRAME } from '../../pets/sprites';
  import PetAlerts from './PetAlerts.svelte';
  import PetChat from './PetChat.svelte';
  import PetSprite from './PetSprite.svelte';

  let { bot }: { bot: BotRecord } = $props();

  const binding = $derived(petState.binding(bot.id));
  const sprite = $derived(petSprite(binding.spriteId));
  const bubble = $derived(petState.bubbles[bot.id]);
  const alerts = $derived(petState.alerts[bot.id] ?? []);

  /** The dock shows the composer while the owner is writing. */
  let composing = $state(false);
  /** The window of the bot's chat. */
  let chatOpen = $state(false);
  /** The stack of notifications. */
  let alertsOpen = $state(false);
  /** The stack is folded until the owner opens it. */
  let alertsExpanded = $state(false);
  let hovered = $state(false);
  let draft = $state('');
  let blink = $state(false);
  let container = $state<HTMLDivElement | null>(null);
  let composerInput = $state<HTMLInputElement | null>(null);
  let drag = $state<{ pointerId: number; offsetX: number; offsetY: number } | null>(null);

  const frame = $derived(bubble ? PET_TALK_FRAME : blink ? PET_BLINK_FRAME : 0);

  /**
   * The pet is anchored to the side it is nearest, so its dock and its window
   * never leave the screen.
   */
  const anchor = $derived.by(() => {
    if (typeof window === 'undefined') return '';
    const centre = binding.x + PET_SIZE / 2;
    const reach = 240;
    if (centre + reach > window.innerWidth) return 'is-anchored-right';
    if (centre - reach < 0) return 'is-anchored-left';
    return '';
  });

  /**
   * The dock goes under the pet, and over it when the pet is too low for the
   * dock to fit. The window goes over the pet, and under it when the pet is
   * too high. The two never share a side.
   */
  const dockAbove = $derived.by(() => {
    if (typeof window === 'undefined') return false;
    return binding.y + PET_SIZE + PET_DOCK_HEIGHT > window.innerHeight;
  });

  const windowBelow = $derived.by(() => {
    if (typeof window === 'undefined') return false;
    const room = binding.y - (dockAbove ? PET_DOCK_HEIGHT + 12 : 0);
    return room < PET_WINDOW_HEIGHT;
  });

  /**
   * The dock is there while the owner is near the pet, and while one of the
   * panels is open: the bell that opened a panel is how the owner closes it.
   */
  const docked = $derived(hovered || composing || alertsOpen || chatOpen);

  /** The bell says how much is waiting, in the words a reader expects. */
  const alertLabel = $derived(
    `${alerts.length} ${alerts.length === 1 ? 'alert' : 'alerts'} from ${bot.name}`
  );

  // A pet that was never placed starts at the bottom right, where it does not
  // cover the conversation. The pet is only mounted while it is expanded, so
  // this runs once and the place is kept.
  onMount(() => {
    if (binding.placed) return;
    const width = typeof window === 'undefined' ? PET_SIZE : window.innerWidth;
    const height = typeof window === 'undefined' ? PET_SIZE : window.innerHeight;
    petState.move(bot.id, width - PET_SIZE - 24, height - PET_SIZE - 84);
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
  }

  onMount(() => {
    document.addEventListener('pointerdown', onDocumentPointerDown, true);
    document.addEventListener('keydown', onDocumentKeyDown);
    return () => {
      document.removeEventListener('pointerdown', onDocumentPointerDown, true);
      document.removeEventListener('keydown', onDocumentKeyDown);
    };
  });

  // The blink: the eyes are gone for a moment, now and then.
  $effect(() => {
    let blinkTimer: ReturnType<typeof setTimeout>;
    let restoreTimer: ReturnType<typeof setTimeout>;
    const schedule = () => {
      blinkTimer = setTimeout(() => {
        blink = true;
        restoreTimer = setTimeout(() => {
          blink = false;
          schedule();
        }, 130);
      }, 2400);
    };
    schedule();
    return () => {
      clearTimeout(blinkTimer);
      clearTimeout(restoreTimer);
    };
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
      offsetY: event.clientY - rect.top
    };
    event.preventDefault();
  }

  function onPointerMove(event: PointerEvent) {
    if (!drag || drag.pointerId !== event.pointerId) return;
    petState.move(bot.id, event.clientX - drag.offsetX, event.clientY - drag.offsetY);
  }

  function onPointerUp(event: PointerEvent) {
    if (!drag || drag.pointerId !== event.pointerId) return;
    drag = null;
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
    }
    composing = false;
  }

  /** The bell is the one panel that keeps its place until it is closed. */
  function toggleAlerts() {
    alertsOpen = !alertsOpen;
    if (alertsOpen) {
      chatOpen = false;
      alertsExpanded = false;
    }
    composing = false;
  }

  async function send() {
    const text = draft.trim();
    if (!text) return;
    const sent = await petState.send(bot, text, {
      connectionId: app.selectedConnectionId,
      modelId: app.selectedModelId
    });
    if (sent) draft = '';
  }
</script>

<div
  class="pet {anchor}"
  class:is-docked={docked}
  class:is-dock-above={dockAbove}
  class:is-window-below={windowBelow}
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
  {#if bubble && !chatOpen && !alertsOpen}
    <button
      class="pet-bubble"
      type="button"
      title="Open this message in {bot.name}'s chat"
      onclick={() => app.openMessage(bot.conversation_id, bubble.messageId)}
    >
      {bubble.text}
    </button>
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
        <PetSprite {sprite} {frame} size={PET_SIZE} />
      </button>
    </ContextMenu.Trigger>
    <ContextMenu.Portal>
      <ContextMenu.Content class="menu-content" sideOffset={6}>
        <ContextMenu.Item class="menu-item" onclick={() => petState.minimize(bot.id)}>
          <EyeOff class="icon-sm" aria-hidden="true" /> Hide the pet
        </ContextMenu.Item>
      </ContextMenu.Content>
    </ContextMenu.Portal>
  </ContextMenu.Root>

  <div class="pet-dock">
    {#if composing}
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

  {#if chatOpen}
    <PetChat {bot} />
  {:else if alertsOpen}
    <PetAlerts
      {bot}
      {alerts}
      expanded={alertsExpanded}
      onexpand={() => (alertsExpanded = true)}
    />
  {/if}
</div>
