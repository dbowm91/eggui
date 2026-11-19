import { describe, expect, it } from 'vitest';
import {
  PET_ANIMATIONS,
  PET_ATLAS_CELL_HEIGHT,
  PET_ATLAS_CELL_WIDTH,
  PET_ATLAS_COLUMNS,
  PET_ATLAS_HEIGHT,
  PET_ATLAS_ROWS,
  PET_ATLAS_SPRITE_VERSION,
  PET_ATLAS_WIDTH,
  isPetAtlasSize,
  isPetManifest,
  petManifest
} from './pet-format';

describe('the pet atlas format', () => {
  it('is the grid a pet made with ChatGPT comes in', () => {
    expect(PET_ATLAS_COLUMNS).toBe(8);
    expect(PET_ATLAS_ROWS).toBe(11);
    expect(PET_ATLAS_CELL_WIDTH).toBe(192);
    expect(PET_ATLAS_CELL_HEIGHT).toBe(208);
    expect(PET_ATLAS_WIDTH).toBe(1536);
    expect(PET_ATLAS_HEIGHT).toBe(2288);
    expect(PET_ATLAS_SPRITE_VERSION).toBe(2);
  });

  it('gives every animation a row of its own', () => {
    const rows = Object.values(PET_ANIMATIONS).map(spec => spec.row);
    expect(new Set(rows).size).toBe(rows.length);
    expect(Math.max(...rows)).toBeLessThan(PET_ATLAS_ROWS);
    for (const spec of Object.values(PET_ANIMATIONS)) {
      expect(spec.frames).toBeGreaterThan(0);
      expect(spec.frames).toBeLessThanOrEqual(PET_ATLAS_COLUMNS);
      expect(spec.fps).toBeGreaterThan(0);
    }
  });

  it('takes only a sheet of the right size', () => {
    expect(isPetAtlasSize(PET_ATLAS_WIDTH, PET_ATLAS_HEIGHT)).toBe(true);
    expect(isPetAtlasSize(PET_ATLAS_CELL_WIDTH, PET_ATLAS_CELL_HEIGHT)).toBe(false);
    expect(isPetAtlasSize(PET_ATLAS_WIDTH, PET_ATLAS_CELL_HEIGHT)).toBe(false);
  });

  it('takes only a manifest of the layout it describes', () => {
    const manifest = petManifest('pigeon', 'Pigeon');
    expect(isPetManifest(manifest)).toBe(true);
    expect(isPetManifest({ ...manifest, sprite_version_number: 1 })).toBe(false);
    expect(
      isPetManifest({ ...manifest, atlas: { ...manifest.atlas, rows: 10 } })
    ).toBe(false);
    expect(isPetManifest({ ...manifest, id: '' })).toBe(false);
    expect(isPetManifest({ ...manifest, name: '' })).toBe(false);
    expect(isPetManifest(null)).toBe(false);
    expect(isPetManifest('pigeon')).toBe(false);
  });
});
