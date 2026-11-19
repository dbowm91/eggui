import { beforeEach, describe, expect, it } from 'vitest';
import { BUNDLED_PETS } from './bundled-pets';
import { DEFAULT_PET_SPRITE_ID, petLibrary, petSprite } from './pet-library.svelte';
import type { AtlasSprite } from './sprites';

function uploaded(id: string): AtlasSprite {
  return {
    kind: 'atlas',
    id,
    name: id,
    description: '',
    src: `/api/v1/pets/${id}/spritesheet`,
    origin: 'uploaded'
  };
}

describe('the pet library', () => {
  beforeEach(() => {
    petLibrary.uploaded = [];
  });

  it('ships the pigeon, and the pigeon is the pet a bot starts with', () => {
    expect(BUNDLED_PETS.map(pet => pet.id)).toContain('pigeon');
    expect(DEFAULT_PET_SPRITE_ID).toBe('pigeon');
  });

  it('keeps the starter pet as a choice', () => {
    expect(petLibrary.all().map(pet => pet.id)).toContain('chicken-top-hat');
  });

  it('gives the renderer the pet the owner brought', () => {
    petLibrary.uploaded = [uploaded('mine')];
    const sprite = petSprite('mine');
    expect(sprite.id).toBe('mine');
    expect(sprite.kind).toBe('atlas');
    expect(sprite.kind === 'atlas' ? sprite.src : '').toBe('/api/v1/pets/mine/spritesheet');
  });

  it('falls back to the pet that ships', () => {
    expect(petSprite('missing').id).toBe(DEFAULT_PET_SPRITE_ID);
    expect(petSprite(null).id).toBe(DEFAULT_PET_SPRITE_ID);
    expect(petSprite(undefined).id).toBe(DEFAULT_PET_SPRITE_ID);
  });
});
