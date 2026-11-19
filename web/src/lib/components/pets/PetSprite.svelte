<script lang="ts">
  import type { PixelSprite } from '../../pets/sprites';
  import { spriteRects } from '../../pets/sprites';

  let {
    sprite,
    frame = 0,
    size = 72,
    label = ''
  }: { sprite: PixelSprite; frame?: number; size?: number; label?: string } = $props();

  // Runs of the same palette key become one rectangle, so a 16×16 sprite is a
  // few dozen shapes and the pixels stay exactly where the art put them.
  const rects = $derived(spriteRects(sprite, frame));
</script>

<svg
  class="pet-sprite"
  width={size}
  height={size}
  viewBox="0 0 {sprite.width} {sprite.height}"
  shape-rendering="crispEdges"
  role={label ? 'img' : 'presentation'}
  aria-label={label || undefined}
  aria-hidden={label ? undefined : 'true'}
>
  {#each rects as rect (rect.x + ':' + rect.y)}
    <rect x={rect.x} y={rect.y} width={rect.width} height={rect.height} fill={rect.color} />
  {/each}
</svg>
