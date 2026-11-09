import { app } from './app-state.svelte';
import type { Folder, FolderPatch, MemoryMode } from './api';

export const projectNameLimitBytes = 80;
export const projectInstructionsLimitBytes = 8_000;

export type ProjectDraft = {
  name: string;
  icon: string;
  color: string;
  instructions: string;
  memoryMode: MemoryMode;
};

class ProjectSettingsController {
  open = $state(false);
  folderId = $state('');

  openFor(id: string) {
    if (!app.folders.some(folder => folder.id === id)) return;
    this.folderId = id;
    this.open = true;
  }

  close() {
    this.open = false;
  }
}

export const projectSettings = new ProjectSettingsController();

export function byteLength(value: string): number {
  return new TextEncoder().encode(value).length;
}

/** The first user-facing validation message, or an empty string when the draft is valid. */
export function validateProjectDraft(draft: ProjectDraft): string {
  if (!draft.name.trim()) return 'A project needs a name.';
  if (byteLength(draft.name.trim()) > projectNameLimitBytes) return 'The project name is too long.';
  if (byteLength(draft.instructions.trim()) > projectInstructionsLimitBytes) return 'Project instructions are too long.';
  return '';
}

/** Only the fields that actually changed, so an unrelated save cannot overwrite a concurrent edit. */
export function projectPatch(folder: Folder, draft: ProjectDraft): FolderPatch {
  const patch: FolderPatch = {};
  const name = draft.name.trim();
  if (name !== folder.name) patch.name = name;
  if (draft.icon !== folder.icon) patch.icon = draft.icon;
  if (draft.color !== folder.color) patch.color = draft.color;
  const instructions = draft.instructions.trim();
  if (instructions !== (folder.instructions ?? '')) patch.instructions = instructions;
  if (draft.memoryMode !== folder.memory_mode) patch.memory_mode = draft.memoryMode;
  return patch;
}
