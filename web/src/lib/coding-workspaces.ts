import type {
  CodingWorkspaceFileEntry,
  CodingWorkspaceFiles,
  CodingWorkspaceSettings,
  CodingWorkspaceState
} from './api';

/** The exact ranges the server validates; the dialog and Settings must not accept anything else. */
export const codingWorkspaceSettingRanges = {
  ttlDays: { min: 0, max: 3650, step: 1 },
  maxWorkspaces: { min: 1, max: 32, step: 1 },
  maxRunning: { min: 1, max: 8, step: 1 },
  idleStopMinutes: { min: 0, max: 240, step: 1 },
  cpus: { min: 1, max: 16, step: 1 },
  memoryMb: { min: 1024, max: 65536, step: 256 },
  homeMb: { min: 512, max: 65536, step: 256 }
} as const;

export type CodingWorkspaceSettingsField = keyof typeof codingWorkspaceSettingRanges;

export type CodingWorkspaceSettingsDraft = {
  ttlDays: number | string | undefined;
  maxWorkspaces: number | string | undefined;
  maxRunning: number | string | undefined;
  idleStopMinutes: number | string | undefined;
  cpus: number | string | undefined;
  memoryMb: number | string | undefined;
  homeMb: number | string | undefined;
};

export type CodingWorkspaceSettingsValues = {
  ttlDays: number;
  maxWorkspaces: number;
  maxRunning: number;
  idleStopMinutes: number;
  cpus: number;
  memoryMb: number;
  homeMb: number;
};

export type CodingWorkspaceSettingsErrors = Partial<Record<CodingWorkspaceSettingsField, string>>;

const settingKeys: Record<CodingWorkspaceSettingsField, keyof CodingWorkspaceSettings> = {
  ttlDays: 'coding_workspace_ttl_days',
  maxWorkspaces: 'coding_max_workspaces',
  maxRunning: 'coding_max_running_workspaces',
  idleStopMinutes: 'coding_idle_stop_minutes',
  cpus: 'coding_workspace_cpus',
  memoryMb: 'coding_workspace_memory_mb',
  homeMb: 'coding_workspace_home_mb'
};

const rangeMessages: Record<CodingWorkspaceSettingsField, string> = {
  ttlDays: 'Use a whole number of days from 0 to 3650. 0 keeps workspaces until you delete them.',
  maxWorkspaces: 'Use a whole number from 1 to 32.',
  maxRunning: 'Use a whole number from 1 to 8.',
  idleStopMinutes: 'Use a whole number of minutes from 0 to 240. 0 never stops an idle VM.',
  cpus: 'Use a whole number from 1 to 16.',
  memoryMb: 'Use 1024–65536 MiB in steps of 256.',
  homeMb: 'Use 512–65536 MiB in steps of 256.'
};

function draftInteger(value: number | string | undefined): number | null {
  if (typeof value === 'undefined') return null;
  if (typeof value === 'number') return Number.isInteger(value) ? value : null;
  const trimmed = value.trim();
  if (!/^\d+$/.test(trimmed)) return null;
  const parsed = Number(trimmed);
  return Number.isSafeInteger(parsed) ? parsed : null;
}

function isInRange(field: CodingWorkspaceSettingsField, value: number): boolean {
  const range = codingWorkspaceSettingRanges[field];
  return value >= range.min && value <= range.max && value % range.step === 0;
}

/** Every invalid field and the range it must satisfy; an empty object means the draft is valid. */
export function validateCodingWorkspaceSettings(draft: CodingWorkspaceSettingsDraft): CodingWorkspaceSettingsErrors {
  const errors: CodingWorkspaceSettingsErrors = {};
  for (const field of Object.keys(codingWorkspaceSettingRanges) as CodingWorkspaceSettingsField[]) {
    const parsed = draftInteger(draft[field]);
    if (parsed === null || !isInRange(field, parsed)) errors[field] = rangeMessages[field];
  }
  return errors;
}

export function codingWorkspaceSettingsValues(draft: CodingWorkspaceSettingsDraft): CodingWorkspaceSettingsValues {
  const values = {} as CodingWorkspaceSettingsValues;
  for (const field of Object.keys(codingWorkspaceSettingRanges) as CodingWorkspaceSettingsField[]) {
    values[field] = draftInteger(draft[field]) ?? 0;
  }
  return values;
}

/** Only the fields that changed, so an unrelated save cannot overwrite a concurrent edit. */
export function codingWorkspaceSettingsPatch(
  draft: CodingWorkspaceSettingsDraft,
  current: CodingWorkspaceSettingsValues
): CodingWorkspaceSettings {
  const values = codingWorkspaceSettingsValues(draft);
  const patch: CodingWorkspaceSettings = {};
  for (const field of Object.keys(codingWorkspaceSettingRanges) as CodingWorkspaceSettingsField[]) {
    if (values[field] !== current[field]) patch[settingKeys[field]] = values[field];
  }
  return patch;
}

export function codingWorkspaceStateLabel(state: CodingWorkspaceState): string {
  switch (state) {
    case 'creating':
      return 'Creating';
    case 'stopped':
      return 'Stopped';
    case 'running':
      return 'Running';
    case 'error':
      return 'Error';
    case 'deleting':
      return 'Deleting';
    case 'deleted':
      return 'Deleted';
  }
}

export function codingWorkspaceStateBadge(state: CodingWorkspaceState): string {
  switch (state) {
    case 'running':
      return 'badge--success';
    case 'creating':
      return 'badge--accent';
    case 'deleting':
      return 'badge--warning';
    case 'error':
      return 'badge--danger';
    default:
      return '';
  }
}

const errorHints: Record<string, string> = {
  runtime_not_ready: 'The coding runtime is not ready. Set it up in Settings → Coding.',
  workspace_busy: 'This workspace is busy with another operation. Wait for it to finish, then try again.',
  workspace_limit:
    'The running limit is reached and every running workspace is busy. Stop one first, or raise the limit in Settings.',
  workspace_exists: 'That conversation already has a workspace.',
  coding_workspace_not_found: 'That workspace no longer exists.',
  invalid_workspace_title: 'Use a workspace title between 1 and 120 characters.',
  invalid_workspace_path: 'That path is not inside the workspace.'
};

/** A stable, honest message for a workspace request failure; never includes a host path. */
export function codingWorkspaceErrorMessage(cause: unknown): string {
  const code = typeof (cause as { code?: unknown })?.code === 'string' ? (cause as { code: string }).code : '';
  const message = cause instanceof Error ? cause.message.trim() : '';
  const hint = errorHints[code];
  if (message && message !== code) return message;
  return hint ?? (message || 'The request could not be completed.');
}

/** Build-artifact directories the manager offers to clean when they appear in a workspace. */
export const codingArtifactNames = ['node_modules', 'dist', 'build', 'target', '.venv', '__pycache__', '.cache'] as const;

export function isCodingArtifactName(name: string): boolean {
  return (codingArtifactNames as readonly string[]).includes(name);
}

export type CodingWorkspaceArtifact = { path: string; name: string; bytes: number };

export type CodingWorkspaceTree = {
  /** Entries at the workspace root, for per-file deletion. */
  root: CodingWorkspaceFileEntry[];
  artifacts: CodingWorkspaceArtifact[];
  listings: number;
  truncated: boolean;
};

export type CodingWorkspaceScanOptions = {
  maxListings?: number;
  maxArtifacts?: number;
  maxDepth?: number;
};

/**
 * A bounded walk of the workspace tree that finds build-artifact directories.
 *
 * The server re-validates every path. The scan only lists directories; it never
 * computes a size and never follows a symlink (the listing never does).
 */
export async function scanCodingWorkspaceArtifacts(
  fetchDirectory: (path: string) => Promise<CodingWorkspaceFiles | null>,
  options: CodingWorkspaceScanOptions = {}
): Promise<CodingWorkspaceTree> {
  const maxListings = options.maxListings ?? 12;
  const maxArtifacts = options.maxArtifacts ?? 40;
  const maxDepth = options.maxDepth ?? 2;
  const queue: { path: string; depth: number }[] = [{ path: '', depth: 0 }];
  const artifacts: CodingWorkspaceArtifact[] = [];
  let root: CodingWorkspaceFileEntry[] = [];
  let listings = 0;
  let truncated = false;

  while (queue.length && listings < maxListings) {
    const current = queue.shift()!;
    const listing = await fetchDirectory(current.path);
    if (!listing) {
      truncated = true;
      break;
    }
    listings += 1;
    if (current.depth === 0) root = listing.entries;
    if (listing.truncated) truncated = true;
    for (const entry of listing.entries) {
      if (entry.kind !== 'dir') continue;
      const path = current.path ? `${current.path}/${entry.name}` : entry.name;
      if (isCodingArtifactName(entry.name)) {
        if (artifacts.length < maxArtifacts) artifacts.push({ path, name: entry.name, bytes: entry.bytes });
        else truncated = true;
      } else if (current.depth + 1 < maxDepth) {
        queue.push({ path, depth: current.depth + 1 });
      }
    }
  }
  if (queue.length) truncated = true;
  return { root, artifacts, listings, truncated };
}
