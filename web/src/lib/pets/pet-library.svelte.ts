// The pets the owner can choose from.
//
// The pets that ship with the app are here already. The ones the owner
// brought are on the server, so they work in every browser on the machine
// rather than in one tab.

import { deletePet, listPets, petSpritesheetUrl, uploadPet, type PetRecord } from '../api';
import { toasts } from '../toasts.svelte';
import { BUNDLED_PETS } from './bundled-pets';
import type { PetSprite } from './sprites';

/** The sheet of an uploaded pet, as the pet the renderer draws. */
function toSprite(record: PetRecord): PetSprite {
  return {
    id: record.id,
    name: record.name,
    description: record.description,
    src: petSpritesheetUrl(record.id),
    origin: 'uploaded'
  };
}

class PetLibrary {
  /** The pets the owner brought, as the server holds them. */
  uploaded = $state<PetSprite[]>([]);
  loading = $state(false);
  error = $state<string | null>(null);
  /** Bumped by reset so a response from an earlier session is discarded. */
  private epoch = 0;
  /** The newest load; an older load never applies or clears loading. */
  private loadToken = 0;
  /** Bumped by upload/remove so a list older than the mutation is discarded. */
  private mutationVersion = 0;

  /**
   * Every pet the owner can choose.
   *
   * The pets that ship come first, then the ones the owner brought: a pet
   * that is already installed is the one the owner is most likely to want.
   */
  all(): PetSprite[] {
    return [...BUNDLED_PETS, ...this.uploaded];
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
    const epoch = this.epoch;
    const token = ++this.loadToken;
    const seenMutation = this.mutationVersion;
    this.loading = true;
    this.error = null;
    try {
      const records = await listPets();
      if (
        epoch !== this.epoch ||
        token !== this.loadToken ||
        seenMutation !== this.mutationVersion
      ) {
        return;
      }
      this.uploaded = records.map(toSprite);
    } catch (cause) {
      if (epoch === this.epoch && token === this.loadToken) {
        this.error = cause instanceof Error ? cause.message : 'The pets could not be read.';
      }
    } finally {
      if (token === this.loadToken) this.loading = false;
    }
  }

  /** Bring a sheet to the server. */
  async upload(file: File, name: string, description = ''): Promise<boolean> {
    const epoch = this.epoch;
    try {
      const record = await uploadPet(file, name, description);
      if (epoch !== this.epoch) return false;
      this.mutationVersion += 1;
      this.uploaded = [...this.uploaded, toSprite(record)];
      return true;
    } catch (cause) {
      if (epoch === this.epoch) {
        toasts.error(cause instanceof Error ? cause.message : 'The pet could not be added.');
      }
      return false;
    }
  }

  /** Take a pet away again. */
  async remove(id: string): Promise<void> {
    const epoch = this.epoch;
    try {
      await deletePet(id);
      if (epoch !== this.epoch) return;
      this.mutationVersion += 1;
      this.uploaded = this.uploaded.filter(pet => pet.id !== id);
    } catch (cause) {
      if (epoch === this.epoch) {
        toasts.error(cause instanceof Error ? cause.message : 'The pet could not be removed.');
      }
    }
  }

  /** Drop server-provided pets on sign-out; in-flight responses are ignored. */
  reset(): void {
    this.epoch += 1;
    this.loadToken += 1;
    this.mutationVersion += 1;
    this.uploaded = [];
    this.loading = false;
    this.error = null;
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
 * A pet that is not there falls back to the one that ships: a pet the owner
 * cannot see is worse than a pet that is not quite the one they asked for.
 * There is no pet after that one: every pet is a sheet, and a sheet that is
 * not there is not a pet.
 */
export function petSprite(id: string | null | undefined): PetSprite | undefined {
  return petLibrary.find(id) ?? petLibrary.find(DEFAULT_PET_SPRITE_ID);
}
