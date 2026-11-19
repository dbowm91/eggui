// The pet atlas format.
//
// A pet made with ChatGPT arrives as one PNG: a grid of cells, one row per
// animation. EggUI reads that layout instead of one of its own, so a pet can
// be imported as it was drawn rather than redrawn pixel by pixel.
//
// The numbers below are the contract between a sheet and the renderer. The
// server checks the same ones before it accepts an upload: a sheet of the
// wrong size is not a pet, it is a picture that would be drawn wrong.

/** The version of the atlas layout EggUI reads. */
export const PET_ATLAS_SPRITE_VERSION = 2;

/** How many frames fit across the sheet. */
export const PET_ATLAS_COLUMNS = 8;

/** How many rows of animations the sheet holds. */
export const PET_ATLAS_ROWS = 11;

/** The size of one frame, in pixels of the sheet. */
export const PET_ATLAS_CELL_WIDTH = 192;
export const PET_ATLAS_CELL_HEIGHT = 208;

/** The size of the whole sheet. */
export const PET_ATLAS_WIDTH = PET_ATLAS_COLUMNS * PET_ATLAS_CELL_WIDTH;
export const PET_ATLAS_HEIGHT = PET_ATLAS_ROWS * PET_ATLAS_CELL_HEIGHT;

/**
 * The animations a pet can be in.
 *
 * Each one is a row of the sheet. The row names are the ones the format uses,
 * so a sheet that was made somewhere else still lands on the right row.
 */
export type PetAnimation =
  | 'idle'
  | 'running'
  | 'running-left'
  | 'running-right'
  | 'waving'
  | 'jumping'
  | 'failed'
  | 'waiting'
  | 'review';

export type PetAnimationSpec = {
  /** The row of the sheet that holds the animation. */
  row: number;
  /** How many frames the row holds. */
  frames: number;
  /** How fast the frames are shown, in frames a second. */
  fps: number;
};

/**
 * The rows of the sheet.
 *
 * The sheet carries no timing, so the pace is chosen here. The quiet ones
 * move slowly enough to be a glance; the busy ones move fast enough to read
 * as work rather than as a picture that is stuck.
 */
export const PET_ANIMATIONS: Record<PetAnimation, PetAnimationSpec> = {
  idle: { row: 0, frames: 6, fps: 6 },
  'running-right': { row: 1, frames: 8, fps: 14 },
  'running-left': { row: 2, frames: 8, fps: 14 },
  waving: { row: 3, frames: 4, fps: 10 },
  jumping: { row: 4, frames: 5, fps: 8 },
  failed: { row: 5, frames: 8, fps: 10 },
  waiting: { row: 6, frames: 6, fps: 5 },
  running: { row: 7, frames: 6, fps: 12 },
  review: { row: 8, frames: 6, fps: 8 }
};

/**
 * The two rows that hold the sixteen look directions.
 *
 * The format draws the head turning all the way round, in steps of 22.5
 * degrees. EggUI keeps the rows in the contract so a sheet is never
 * mistaken for one with fewer rows, but the pet does not turn its head yet.
 */
export const PET_LOOK_ROWS: readonly number[] = [9, 10];
/** How many look directions the sheet holds. */
export const PET_LOOK_FRAMES = 16;

/** The manifest that describes a pet: the sheet, and what to call it. */
export type PetManifest = {
  id: string;
  name: string;
  description: string;
  sprite_version_number: number;
  atlas: {
    columns: number;
    rows: number;
    cell_width: number;
    cell_height: number;
    width: number;
    height: number;
  };
};

/**
 * True when a picture is a sheet of the right size.
 *
 * The importer and the upload route both ask this before they keep a file:
 * the size is what says the sheet follows the format, and a picture that
 * does not would be drawn with the wrong cells.
 */
export function isPetAtlasSize(width: number, height: number): boolean {
  return width === PET_ATLAS_WIDTH && height === PET_ATLAS_HEIGHT;
}

/**
 * The manifest for a pet, built from the format.
 *
 * The atlas numbers are the format's, not the file's: a manifest is a promise
 * about how the sheet is laid out, and the sheet is checked against it.
 */
export function petManifest(
  id: string,
  name: string,
  description = '',
  spriteVersion = PET_ATLAS_SPRITE_VERSION
): PetManifest {
  return {
    id,
    name,
    description,
    sprite_version_number: spriteVersion,
    atlas: {
      columns: PET_ATLAS_COLUMNS,
      rows: PET_ATLAS_ROWS,
      cell_width: PET_ATLAS_CELL_WIDTH,
      cell_height: PET_ATLAS_CELL_HEIGHT,
      width: PET_ATLAS_WIDTH,
      height: PET_ATLAS_HEIGHT
    }
  };
}

/**
 * True when a manifest describes a sheet EggUI can draw.
 *
 * A manifest that names a different layout is refused rather than drawn
 * wrongly: the sheet is the pet, and a pet drawn from the wrong cells is
 * not the pet the owner imported.
 */
export function isPetManifest(value: unknown): value is PetManifest {
  if (!value || typeof value !== 'object') return false;
  const manifest = value as Partial<PetManifest>;
  if (typeof manifest.id !== 'string' || !manifest.id) return false;
  if (typeof manifest.name !== 'string' || !manifest.name) return false;
  if (manifest.sprite_version_number !== PET_ATLAS_SPRITE_VERSION) return false;
  const atlas = manifest.atlas;
  if (!atlas || typeof atlas !== 'object') return false;
  return (
    atlas.columns === PET_ATLAS_COLUMNS &&
    atlas.rows === PET_ATLAS_ROWS &&
    atlas.cell_width === PET_ATLAS_CELL_WIDTH &&
    atlas.cell_height === PET_ATLAS_CELL_HEIGHT &&
    atlas.width === PET_ATLAS_WIDTH &&
    atlas.height === PET_ATLAS_HEIGHT
  );
}
