<script lang="ts">
  import { X } from '@lucide/svelte';
  import { onMount } from 'svelte';
  import type { BotRecord } from '../../api';
  import { app } from '../../app-state.svelte';
  import { petState, PET_SIZE } from '../../pets/pet-state.svelte';
  import { petSprite, PET_BLINK_FRAME, PET_TALK_FRAME } from '../../pets/sprites';
  import PetSprite from './PetSprite.svelte';

  let { bot }: { bot: BotRecord } = $props();

  const binding = $derived(petState.binding(bot.id));
  const sprite = $derived(petSprite(binding.spriteId));
  const bubble = $derived(petState.bubbles[bot.id]);

  let open = $state(false);
  let draft = $state('');
  let blink = $state(false);
  let container = $state<HTMLDivElement | null>(null);
  let drag = $state<{ pointerId: number; offsetX: number; offsetY: number } | null>(null);

  const frame = $derived(bubble ? PET_TALK_FRAME : blink ? PET_BLINK_FRAME : 0);

  /**
   * The composer and the bubble are centred on the pet, but they never leave
   * the window: near a side they hang off the pet instead.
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
   * The composer sits under the pet. A pet low in the window has no room for
   * it, so the composer goes over the pet and the bubble steps aside for it.
   */
  const raised = $derived.by(() => {
    if (typeof window === 'undefined') return false;
    return binding.y + PET_SIZE + 60 > window.innerHeight;
  });

  // A pet that was never placed starts at the bottom right, where it does not
  // cover the conversation. The pet is only mounted while it is expanded, so
  // this runs once and the place is kept.
  onMount(() => {
    if (binding.placed) return;
    const width = typeof window === 'undefined' ? PET_SIZE : window.innerWidth;
    const height = typeof window === 'undefined' ? PET_SIZE : window.innerHeight;
    petState.move(bot.id, width - PET_SIZE - 24, height - PET_SIZE - 84);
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

  function onFocusOut(event: FocusEvent) {
    const next = event.relatedTarget;
    if (next instanceof Node && container?.contains(next)) return;
    open = false;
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
  class:is-open={open}
  class:is-raised={raised}
  bind:this={container}
  style="left: {binding.x}px; top: {binding.y}px;"
  data-pet-id={bot.id}
  role="group"
  aria-label="{bot.name}'s pet"
  onpointerenter={() => (open = true)}
  onpointerleave={() => (open = false)}
  onfocusin={() => (open = true)}
  onfocusout={onFocusOut}
>
  {#if bubble}
    <button
      class="pet-bubble"
      type="button"
      title="Open this message in {bot.name}'s chat"
      onclick={() => app.openMessage(bot.conversation_id, bubble.messageId)}
    >
      {bubble.text}
    </button>
  {/if}

  <div class="pet-figure" class:is-dragging={drag !== null}>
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
    <button
      class="pet-minimize"
      type="button"
      aria-label="Hide {bot.name}'s pet"
      title="Hide {bot.name}'s pet"
      onclick={() => petState.minimize(bot.id)}
    >
      <X class="icon-sm" aria-hidden="true" />
    </button>
  </div>

  <form
    class="pet-composer"
    onsubmit={(event: SubmitEvent) => {
      event.preventDefault();
      void send();
    }}
  >
    <input
      class="input pet-composer-input"
      bind:value={draft}
      maxlength="2000"
      placeholder="Message {bot.name}"
      aria-label="Message {bot.name}"
    />
    <button class="btn btn--primary btn--sm pet-composer-send" type="submit">Send</button>
  </form>
</div>
