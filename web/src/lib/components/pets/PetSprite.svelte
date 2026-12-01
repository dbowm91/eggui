<script lang="ts">
  import {
    PET_ANIMATIONS,
    PET_ATLAS_CELL_HEIGHT,
    PET_ATLAS_CELL_WIDTH,
    PET_ATLAS_COLUMNS,
    PET_ATLAS_ROWS,
    type PetAnimation
  } from '../../pets/pet-format';
  import type { PetSprite } from '../../pets/sprites';

  let {
    sprite,
    animation = 'idle',
    size = 72,
    label = ''
  }: {
    sprite: PetSprite;
    animation?: PetAnimation;
    size?: number;
    label?: string;
  } = $props();

  /** The frame of the sheet that is showing. */
  let sheetFrame = $state(0);

  // A sheet animates itself: the frames of the row are shown one after the
  // other, at the pace of the animation. The sheet carries no timing of its
  // own, so the pace comes from the format.
  $effect(() => {
    const spec = PET_ANIMATIONS[animation];
    sheetFrame = 0;
    const timer = setInterval(() => {
      sheetFrame = (sheetFrame + 1) % spec.frames;
    }, Math.round(1000 / spec.fps));
    return () => clearInterval(timer);
  });

  /**
   * The cell of the sheet that is showing.
   *
   * The cell keeps the shape the format gives it: a pet is drawn as tall as
   * the box allows and as wide as that makes it, so a bird is not stretched
   * to fill a square that was drawn for something else.
   */
  const cell = $derived.by(() => {
    const spec = PET_ANIMATIONS[animation];
    const column = sheetFrame % spec.frames;
    const scale = size / PET_ATLAS_CELL_HEIGHT;
    return {
      src: sprite.src,
      width: PET_ATLAS_CELL_WIDTH * scale,
      height: PET_ATLAS_CELL_HEIGHT * scale,
      sheetWidth: PET_ATLAS_COLUMNS * PET_ATLAS_CELL_WIDTH * scale,
      sheetHeight: PET_ATLAS_ROWS * PET_ATLAS_CELL_HEIGHT * scale,
      offsetX: column * PET_ATLAS_CELL_WIDTH * scale,
      offsetY: spec.row * PET_ATLAS_CELL_HEIGHT * scale
    };
  });

  const atlasStyle = $derived(
    `width: ${cell.width}px; height: ${cell.height}px; ` +
      `background-image: url("${cell.src}"); ` +
      `background-size: ${cell.sheetWidth}px ${cell.sheetHeight}px; ` +
      `background-position: -${cell.offsetX}px -${cell.offsetY}px;`
  );
</script>

<div
  class="pet-sprite pet-sprite--atlas"
  style={atlasStyle}
  data-animation={animation}
  role={label ? 'img' : 'presentation'}
  aria-label={label || undefined}
  aria-hidden={label ? undefined : 'true'}
></div>
