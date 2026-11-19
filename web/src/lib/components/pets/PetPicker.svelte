<script lang="ts">
  import { Trash2, Upload } from '@lucide/svelte';
  import { petLibrary } from '../../pets/pet-library.svelte';
  import type { PetSprite } from '../../pets/sprites';
  import PetSpriteView from './PetSprite.svelte';

  let {
    current,
    onchoose
  }: {
    /** The pet the bot has now. */
    current: string;
    /** The owner picked a pet. */
    onchoose: (id: string) => void;
  } = $props();

  const pets = $derived(petLibrary.all());
  let busy = $state(false);
  let note = $state<string | null>(null);

  /**
   * The name of a pet that is being brought.
   *
   * The file is called after the pet, so the name comes from the file: the
   * owner is not asked to type what the picture already says.
   */
  function nameOf(file: File): string {
    const stem = file.name.replace(/\.[^.]+$/, '').replace(/-?spritesheet$/i, '');
    return stem.replace(/[-_]+/g, ' ').replace(/\b\w/g, letter => letter.toUpperCase()) || 'Pet';
  }

  async function onFile(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (!file) return;
    busy = true;
    note = null;
    const added = await petLibrary.upload(file, nameOf(file));
    busy = false;
    if (added) note = 'The pet was added.';
    input.value = '';
  }

  async function remove(id: string) {
    await petLibrary.remove(id);
  }
</script>

<div class="pet-picker">
  <div class="pet-picker-list">
    {#each pets as pet (pet.id)}
      <div class="pet-picker-row">
        <button
          class="pet-picker-pet"
          class:is-current={pet.id === current}
          type="button"
          aria-pressed={pet.id === current}
          onclick={() => onchoose(pet.id)}
        >
          <PetSpriteView sprite={pet} animation="idle" size={26} />
          <span class="pet-picker-name">{pet.name}</span>
          {#if pet.kind === 'atlas' && pet.origin === 'uploaded'}
            <span class="pet-picker-origin">yours</span>
          {/if}
        </button>
        {#if pet.kind === 'atlas' && pet.origin === 'uploaded'}
          <button
            class="pet-picker-remove"
            type="button"
            aria-label="Remove {pet.name}"
            title="Remove {pet.name}"
            onclick={() => remove(pet.id)}
          >
            <Trash2 class="icon-sm" aria-hidden="true" />
          </button>
        {/if}
      </div>
    {/each}
  </div>

  <label class="pet-picker-upload btn btn--sm">
    <Upload class="icon-sm" aria-hidden="true" />
    {busy ? 'Adding…' : 'Add a pet'}
    <input
      class="sr-only"
      type="file"
      accept="image/png,.png"
      disabled={busy}
      onchange={onFile}
    />
  </label>

  {#if note}
    <p class="pet-picker-note">{note}</p>
  {/if}
  {#if petLibrary.error}
    <p class="pet-picker-note pet-picker-note--error">{petLibrary.error}</p>
  {/if}
</div>
