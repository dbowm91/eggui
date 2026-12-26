import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../api')>();
  return {
    ...actual,
    listPets: vi.fn(),
    uploadPet: vi.fn(),
    deletePet: vi.fn()
  };
});

import * as api from '../api';
import { petLibrary } from './pet-library.svelte';
import { toasts } from '../toasts.svelte';
import type { PetRecord } from '../api';

function record(id: string, name = id): PetRecord {
  return {
    id,
    name,
    description: '',
    sprite_version_number: 1,
    atlas: { cell_height: 1, cell_width: 1, columns: 1, height: 1, rows: 1, width: 1 }
  };
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (cause: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function file(name = 'pet.png'): File {
  return new File(['sheet'], name, { type: 'image/png' });
}

beforeEach(() => {
  vi.mocked(api.listPets).mockReset().mockResolvedValue([]);
  vi.mocked(api.uploadPet).mockReset();
  vi.mocked(api.deletePet).mockReset().mockResolvedValue(undefined);
  petLibrary.reset();
  toasts.clear();
});

afterEach(() => {
  petLibrary.reset();
  toasts.clear();
  vi.restoreAllMocks();
});

describe('pet library request races', () => {
  it('keeps an upload that completes while an older list is still in flight', async () => {
    const slow = deferred<PetRecord[]>();
    vi.mocked(api.listPets).mockReturnValueOnce(slow.promise);
    const loading = petLibrary.load();
    vi.mocked(api.uploadPet).mockResolvedValueOnce(record('mine'));
    expect(await petLibrary.upload(file('mine.png'), 'Mine')).toBe(true);
    expect(petLibrary.uploaded.map(pet => pet.id)).toEqual(['mine']);

    slow.resolve([record('server')]);
    await loading;
    expect(petLibrary.uploaded.map(pet => pet.id)).toEqual(['mine']);
    expect(petLibrary.loading).toBe(false);
  });

  it('does not resurrect a pet removed while an older list is in flight', async () => {
    vi.mocked(api.uploadPet).mockResolvedValueOnce(record('mine'));
    await petLibrary.upload(file('mine.png'), 'Mine');
    expect(petLibrary.uploaded.map(pet => pet.id)).toEqual(['mine']);

    const slow = deferred<PetRecord[]>();
    vi.mocked(api.listPets).mockReturnValueOnce(slow.promise);
    const loading = petLibrary.load();
    await petLibrary.remove('mine');
    expect(petLibrary.uploaded).toEqual([]);

    slow.resolve([record('mine')]);
    await loading;
    expect(petLibrary.uploaded).toEqual([]);
  });

  it('applies the newest of two concurrent loads', async () => {
    const slow = deferred<PetRecord[]>();
    const fast = deferred<PetRecord[]>();
    vi.mocked(api.listPets).mockReturnValueOnce(slow.promise).mockReturnValueOnce(fast.promise);
    const first = petLibrary.load();
    const second = petLibrary.load();
    fast.resolve([record('newer')]);
    await second;
    expect(petLibrary.uploaded.map(pet => pet.id)).toEqual(['newer']);
    slow.resolve([record('older')]);
    await first;
    expect(petLibrary.uploaded.map(pet => pet.id)).toEqual(['newer']);
    expect(petLibrary.loading).toBe(false);
  });

  it('clears server pets on reset and ignores an in-flight load and its error', async () => {
    vi.mocked(api.uploadPet).mockResolvedValueOnce(record('old'));
    await petLibrary.upload(file('old.png'), 'Old');
    expect(petLibrary.uploaded.map(pet => pet.id)).toEqual(['old']);

    const slow = deferred<PetRecord[]>();
    vi.mocked(api.listPets).mockReturnValueOnce(slow.promise);
    const loading = petLibrary.load();
    expect(petLibrary.loading).toBe(true);

    petLibrary.reset();
    expect(petLibrary.uploaded).toEqual([]);
    expect(petLibrary.loading).toBe(false);
    expect(petLibrary.error).toBeNull();

    slow.reject(new Error('late failure'));
    await loading;
    expect(petLibrary.uploaded).toEqual([]);
    expect(petLibrary.loading).toBe(false);
    expect(petLibrary.error).toBeNull();
  });

  it('ignores an upload that settles after reset and does not toast its failure', async () => {
    const settled = deferred<PetRecord>();
    vi.mocked(api.uploadPet).mockReturnValueOnce(settled.promise);
    const uploading = petLibrary.upload(file('old.png'), 'Old');
    petLibrary.reset();
    settled.resolve(record('old'));
    expect(await uploading).toBe(false);
    expect(petLibrary.uploaded).toEqual([]);

    const failing = deferred<PetRecord>();
    vi.mocked(api.uploadPet).mockReturnValueOnce(failing.promise);
    const failingUpload = petLibrary.upload(file('old.png'), 'Old');
    const error = vi.spyOn(toasts, 'error');
    petLibrary.reset();
    failing.reject(new Error('late failure'));
    expect(await failingUpload).toBe(false);
    expect(error).not.toHaveBeenCalled();
  });
});
