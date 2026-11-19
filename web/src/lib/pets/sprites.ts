// Pets M001: the art a pet is drawn from.
//
// A pet is one of two kinds. The starter pet is pixel art: a grid of palette
// keys drawn as SVG rectangles, so the pixels stay square. Every other pet is
// a sheet: one PNG in the atlas format, with a row per animation.
//
// The art is local: a pet is a companion the owner keeps, not a model
// artefact, so the sheet and the binding that ties a pet to a bot both live
// with the owner.

import type { PetAnimation } from './pet-format';

export type PixelSprite = {
  kind: 'pixel';
  id: string;
  name: string;
  /** The grid width and height, in pixels. */
  width: number;
  height: number;
  /** Palette key to CSS colour. A key that is missing here is transparent. */
  palette: Record<string, string>;
  /** One entry per animation frame; each frame is one row of palette keys. */
  frames: string[][];
};

/**
 * A pet drawn from a sheet.
 *
 * The sheet follows the atlas format, so its size is the format's and not the
 * pet's: two sheets are laid out the same way, and only the picture differs.
 */
export type AtlasSprite = {
  kind: 'atlas';
  id: string;
  name: string;
  description: string;
  /** Where the sheet is fetched from. */
  src: string;
  /** Whether the sheet ships with the app or the owner brought it. */
  origin: 'bundled' | 'uploaded';
};

export type PetSprite = PixelSprite | AtlasSprite;

export type PixelRect = {
  x: number;
  y: number;
  width: number;
  height: number;
  color: string;
};

/** The starter pet: a chicken in a little top hat. */
const CHICKEN_PALETTE = {
  k: '#221c1a',
  w: '#fffdf6',
  s: '#e7e1d0',
  r: '#e23b3b',
  o: '#f5a524'
};

const CHICKEN_IDLE = [
  '......kkkk......',
  '......kkkk......',
  '......wwww......',
  '....kkkkkkkk....',
  '.....wwwwww.....',
  '...rrwwwwww.....',
  '...rrwwwwww.....',
  '.....wkwwkw.....',
  '.....wwwwww.....',
  '.......oo.......',
  '.......rr.......',
  '....wwwwwwww....',
  '...wwwwwwwwww...',
  '...swwwwwwwws...',
  '.....o...o......',
  '....ooo.ooo.....'
];

/** The blink: the eyes are gone for a frame. */
const CHICKEN_BLINK = CHICKEN_IDLE.map((row, index) =>
  index === 7 ? '.....wwwwww.....' : row
);

/** The talk: the beak is open. */
const CHICKEN_TALK = CHICKEN_IDLE.map((row, index) =>
  index === 9 ? '......o..o......' : row
);

export const chickenTopHat: PixelSprite = {
  kind: 'pixel',
  id: 'chicken-top-hat',
  name: 'Top-hat chicken',
  width: 16,
  height: 16,
  palette: CHICKEN_PALETTE,
  frames: [CHICKEN_IDLE, CHICKEN_BLINK, CHICKEN_TALK]
};

/** The frame that shows the pet talking. */
export const PET_TALK_FRAME = 2;
/** The frame that blinks. */
export const PET_BLINK_FRAME = 1;

/**
 * The pets that are drawn as pixel art.
 *
 * The starter pet is the only one: every other pet is a sheet, and the
 * sheets are found through the pet library.
 */
export const PET_SPRITES: PixelSprite[] = [chickenTopHat];

/**
 * The frame a pixel pet shows for an animation.
 *
 * The pixel art has three frames and no rows, so the animations that have no
 * frame of their own borrow the talking one: a pet that is working looks like
 * a pet that is talking.
 */
export function pixelFrameFor(animation: PetAnimation): number {
  switch (animation) {
    case 'failed':
    case 'waiting':
    case 'review':
    case 'running':
    case 'running-left':
    case 'running-right':
    case 'waving':
    case 'jumping':
      return PET_TALK_FRAME;
    default:
      return 0;
  }
}

/**
 * The drawn rectangles of one frame.
 *
 * Runs of the same palette key become one rectangle: a 16×16 sprite is a few
 * dozen shapes instead of 256, and the pixels stay exactly where the art put
 * them.
 */
export function spriteRects(sprite: PixelSprite, frame = 0): PixelRect[] {
  const rows = sprite.frames[frame] ?? sprite.frames[0] ?? [];
  const rects: PixelRect[] = [];
  rows.forEach((row, y) => {
    let x = 0;
    while (x < row.length) {
      const key = row[x];
      const color = key === '.' ? undefined : sprite.palette[key];
      if (!color) {
        x += 1;
        continue;
      }
      let width = 1;
      while (x + width < row.length && row[x + width] === key) width += 1;
      rects.push({ x, y, width, height: 1, color });
      x += width;
    }
  });
  return rects;
}
