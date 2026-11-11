<script lang="ts">
  import { Dialog } from 'bits-ui';
  import { ChevronDown, LoaderCircle } from '@lucide/svelte';
  import { tick } from 'svelte';
  import { app } from '../../app-state.svelte';
  import {
    byteLength,
    projectInstructionsLimitBytes,
    projectPatch,
    projectSettings,
    projectNameLimitBytes,
    validateProjectDraft
  } from '../../project-settings.svelte';
  import { memoryModeExplanations, memoryModeOptions } from '../../memory';
  import type { MemoryMode } from '../../api';
  import { toasts } from '../../toasts.svelte';
  import ProjectIcon from './ProjectIcon.svelte';
  import ProjectIconPicker from './ProjectIconPicker.svelte';
  import { withoutStyle } from '../ui/props';


  let loadedFor = '';
  let name = $state('');
  let icon = $state('folder');
  let color = $state('slate');
  let instructions = $state('');
  let memoryMode = $state<MemoryMode>('inherit_global');
  let pickerOpen = $state(false);
  let busy = $state(false);
  let error = $state('');
  let nameEl = $state<HTMLInputElement | null>(null);

  const folder = $derived(app.folders.find(item => item.id === projectSettings.folderId) ?? null);
  const instructionsBytes = $derived(byteLength(instructions.trim()));
  const nameBytes = $derived(byteLength(name.trim()));

  $effect(() => {
    if (!projectSettings.open) {
      loadedFor = '';
      return;
    }
    const id = projectSettings.folderId;
    if (loadedFor === id) return;
    const current = app.folders.find(item => item.id === id);
    if (!current) {
      projectSettings.close();
      return;
    }
    loadedFor = id;
    name = current.name;
    icon = current.icon;
    color = current.color;
    instructions = current.instructions ?? '';
    memoryMode = current.memory_mode;
    pickerOpen = false;
    busy = false;
    error = '';
    void tick().then(() => nameEl?.focus());
  });

  // A project deleted elsewhere closes the dialog on the next folder refresh.
  $effect(() => {
    if (!projectSettings.open) return;
    if (!app.folders.some(item => item.id === projectSettings.folderId)) projectSettings.close();
  });

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (!folder || busy) return;
    error = '';
    const draft = { name, icon, color, instructions, memoryMode };
    const message = validateProjectDraft(draft);
    if (message) {
      error = message;
      if (!name.trim() || nameBytes > projectNameLimitBytes) nameEl?.focus();
      return;
    }
    const patch = projectPatch(folder, draft);
    if (!Object.keys(patch).length) {
      projectSettings.close();
      return;
    }
    busy = true;
    try {
      await app.saveProject(folder.id, patch);
      projectSettings.close();
      toasts.success('Project updated.');
    } catch (cause) {
      error = cause instanceof Error ? cause.message : 'The project could not be saved.';
    } finally {
      busy = false;
    }
  }

  function cancel() {
    projectSettings.close();
  }

  async function reviewMemories() {
    const id = projectSettings.folderId;
    projectSettings.close();
    await app.openMemorySettings(id);
  }
</script>

<Dialog.Root open={projectSettings.open} onOpenChange={(open) => { if (!open) cancel(); }}>
  <Dialog.Overlay>
    {#snippet child({ props })}
      {@const overlayProps = withoutStyle(props)}
      <div {...overlayProps} class="dialog-overlay"></div>
    {/snippet}
  </Dialog.Overlay>
  <Dialog.Content preventScroll={false} preventOverflowTextSelection={false}>
    {#snippet child({ props })}
      {@const contentProps = withoutStyle(props)}
      <div {...contentProps} class="dialog-content project-settings">
        <div class="dialog-header">
          <Dialog.Title class="dialog-title">Project settings</Dialog.Title>
        </div>
        <form id="project-settings-form" class="dialog-body project-settings-body" onsubmit={save}>
          <div class="project-settings-identity">
            <button
              type="button"
              class="project-identity-button"
              aria-expanded={pickerOpen}
              onclick={() => (pickerOpen = !pickerOpen)}
            >
              <span class="project-identity-icon"><ProjectIcon {icon} {color} size={20} /></span>
              <span class="project-identity-copy">
                <span class="sr-only">Change project icon for </span>
                <strong>{name.trim() || 'Untitled project'}</strong>
                <small>Icon and color</small>
              </span>
              <ChevronDown class="icon-sm" aria-hidden="true" />
            </button>
            {#if pickerOpen}
              <div class="project-settings-picker">
                <ProjectIconPicker
                  {icon}
                  {color}
                  onchange={(nextIcon, nextColor) => { icon = nextIcon; color = nextColor; }}
                />
              </div>
            {/if}
          </div>

          <div class="field">
            <label for="project-settings-name">Name</label>
            <input
              class="input"
              id="project-settings-name"
              bind:this={nameEl}
              bind:value={name}
              maxlength="80"
              required
              aria-describedby="project-name-hint"
            />
            <span class="hint" id="project-name-hint">Shown beside the project icon in the sidebar.</span>
          </div>

          <div class="field">
            <label for="project-settings-instructions">Project instructions</label>
            <textarea
              class="textarea"
              id="project-settings-instructions"
              bind:value={instructions}
              rows="6"
              maxlength="8000"
              aria-describedby="project-instructions-hint"
              placeholder="Optional. Applies to every future run in this project."
            ></textarea>
            <span class="hint" id="project-instructions-hint">
              Applies to future runs in this project. Conversation instructions are applied after project
              instructions. Instructions are not memory and are not rewritten automatically.
              <span class="project-instructions-count">{instructionsBytes} / {projectInstructionsLimitBytes} bytes</span>
            </span>
          </div>

          <div class="field">
            <label for="project-settings-memory">Memory</label>
            <select class="input" id="project-settings-memory" bind:value={memoryMode} aria-describedby="project-memory-hint">
              {#each memoryModeOptions as [value, label] (value)}
                <option {value}>{label}</option>
              {/each}
            </select>
            <span class="hint" id="project-memory-hint">{memoryModeExplanations[memoryMode]}</span>
          </div>

          <button type="button" class="btn btn--ghost btn--sm project-memories-link" onclick={() => void reviewMemories()}>
            Review project memories
          </button>

          {#if error}
            <p class="project-settings-error" role="alert">{error}</p>
          {/if}
        </form>
        <div class="dialog-footer">
          <button type="button" class="btn btn--secondary" onclick={cancel} disabled={busy}>Cancel</button>
          <button type="submit" form="project-settings-form" class="btn btn--primary" disabled={busy}>
            {#if busy}<LoaderCircle class="icon-sm spin" aria-hidden="true" />{/if}
            Save
          </button>
        </div>
      </div>
    {/snippet}
  </Dialog.Content>
</Dialog.Root>
