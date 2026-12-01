import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { beforeEach, describe, expect, it } from 'vitest';
import { BUNDLED_PETS } from './bundled-pets';
import { DEFAULT_PET_SPRITE_ID, petLibrary, petSprite } from './pet-library.svelte';
import { PET_ATLAS_HEIGHT, PET_ATLAS_WIDTH } from './pet-format';
import type { PetSprite } from './sprites';

function uploaded(id: string): PetSprite {
  return {
    id,
    name: id,
    description: '',
    src: `/api/v1/pets/${id}/spritesheet`,
    origin: 'uploaded'
  };
}

/**
 * A file that ships with the app, by its name in the assets folder.
 *
 * Vitest serves the modules over an internal URL, so the folder is read from
 * the package root that `npm --prefix web run test` runs in.
 */
function asset(name: string): string {
  return `${process.cwd()}/src/lib/pets/assets/${name}`;
}

/**
 * The size of a PNG, read from its header.
 *
 * The sheet is what the pet is drawn from, so its size is the thing that has
 * to be right: a sheet of the wrong size is drawn from the wrong cells.
 */
function pngSize(name: string): { width: number; height: number } {
  const png = readFileSync(asset(name));
  const view = new DataView(png.buffer, png.byteOffset, png.byteLength);
  return { width: view.getUint32(16), height: view.getUint32(20) };
}

describe('the pet library', () => {
  beforeEach(() => {
    petLibrary.uploaded = [];
  });

  it('ships the pigeon, and the pigeon is the pet a bot starts with', () => {
    expect(BUNDLED_PETS.map(pet => pet.id)).toContain('pigeon');
    expect(DEFAULT_PET_SPRITE_ID).toBe('pigeon');
  });

  it('ships the pets that came with the app', () => {
    expect(BUNDLED_PETS.map(pet => pet.id)).toEqual(
      expect.arrayContaining(['pigeon', 'percy', 'inky', 'ferris-the-crab', 'egg'])
    );
    expect(BUNDLED_PETS.map(pet => pet.name)).toEqual(
      expect.arrayContaining(['Pigeon', 'Percy', 'Inky', 'Ferris the Crab', 'Egg'])
    );
  });

  it('every pet that ships has a sheet of the right size, and a manifest', () => {
    const sheets = readdirSync(`${process.cwd()}/src/lib/pets/assets`).filter(name =>
      name.endsWith('.png')
    );
    expect(sheets.length).toBeGreaterThan(0);
    for (const sheet of sheets) {
      expect(existsSync(asset(sheet.replace(/\.png$/, '.json')))).toBe(true);
      const size = pngSize(sheet);
      expect(`${sheet} is ${size.width}x${size.height}`).toBe(
        `${sheet} is ${PET_ATLAS_WIDTH}x${PET_ATLAS_HEIGHT}`
      );
    }
  });

  it('gives the renderer the pet the owner brought', () => {
    petLibrary.uploaded = [uploaded('mine')];
    const sprite = petSprite('mine');
    expect(sprite?.id).toBe('mine');
    expect(sprite?.src).toBe('/api/v1/pets/mine/spritesheet');
  });

  it('falls back to the pet that ships', () => {
    expect(petSprite('missing')?.id).toBe(DEFAULT_PET_SPRITE_ID);
    expect(petSprite(null)?.id).toBe(DEFAULT_PET_SPRITE_ID);
    expect(petSprite(undefined)?.id).toBe(DEFAULT_PET_SPRITE_ID);
  });
});
