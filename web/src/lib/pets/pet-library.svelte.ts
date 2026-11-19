// The pets the owner can choose from.
//
// The pets that ship with the app are here already. The ones the owner
// brought are on the server, so they work in every browser on the machine
// rather than in one tab.

import { deletePet, listPets, petSpritesheetUrl, uploadPet, type PetRecord } from '../api';
import { toasts } from '../toasts.svelte';
import { BUNDLED_PETS } from './bundled-pets';
import { chickenTopHat, PET_SPRITES, type AtlasSprite, type PetSprite } from './sprites';

/** The sheet of an uploaded pet, as the pet the renderer draws. */
function toSprite(record: PetRecord): AtlasSprite {
  return {
    kind: 'atlas',
    id: record.id,
    name: record.name,
    description: record.description,
    src: petSpritesheetUrl(record.id),
    origin: 'uploaded'
  };
}

class PetLibrary {
  /** The pets the owner brought, as the server holds them. */
  uploaded = $state<AtlasSprite[]>([]);
  loading = $state(false);
  error = $state<string | null>(null);

  /**
   * Every pet the owner can choose.
   *
   * The pets that ship come first, then the ones the owner brought: a pet
   * that is already installed is the one the owner is most likely to want.
   */
  all(): PetSprite[] {
    return [...BUNDLED_PETS, ...PET_SPRITES, ...this.uploaded];
  }

  /** The pet with an id, when there is one. */
  find(id: string | null | undefined): PetSprite | undefined {
    if (!id) return undefined;
    return this.all().find(pet => pet.id === id);
  }

  /**
   * Read the pets the owner brought.
   *
   * A server that cannot be reached leaves the pets that ship with the app
   * in place: a pet is a companion, and a missing list is not a reason to
   * take the pet off the screen.
   */
  async load(): Promise<void> {
    this.loading = true;
    this.error = null;
    try {
      const records = await listPets();
      this.uploaded = records.map(toSprite);
    } catch (cause) {
      this.error = cause instanceof Error ? cause.message : 'The pets could not be read.';
    } finally {
      this.loading = false;
    }
  }

  /** Bring a sheet to the server. */
  async upload(file: File, name: string, description = ''): Promise<boolean> {
    try {
      const record = await uploadPet(file, name, description);
      this.uploaded = [...this.uploaded, toSprite(record)];
      return true;
    } catch (cause) {
      toasts.error(cause instanceof Error ? cause.message : 'The pet could not be added.');
      return false;
    }
  }

  /** Take a pet away again. */
  async remove(id: string): Promise<void> {
    try {
      await deletePet(id);
      this.uploaded = this.uploaded.filter(pet => pet.id !== id);
    } catch (cause) {
      toasts.error(cause instanceof Error ? cause.message : 'The pet could not be removed.');
    }
  }
}

export const petLibrary = new PetLibrary();

/**
 * The pet a new bot starts with.
 *
 * The pigeon ships with the app and is the pet a bot gets when it has none.
 */
export const DEFAULT_PET_SPRITE_ID = 'pigeon';

/**
 * The sprite for an id.
 *
 * A pet that is not there falls back to the one that ships, and that one
 * falls back to the starter pet: a pet the owner cannot see is worse than a
 * pet that is not quite the one they asked for.
 */
export function petSprite(id: string | null | undefined): PetSprite {
  return (
    petLibrary.find(id) ??
    petLibrary.find(DEFAULT_PET_SPRITE_ID) ??
    chickenTopHat
  );
}
