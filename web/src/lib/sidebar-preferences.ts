export const SIDEBAR_DEFAULT_WIDTH = 274;
export const SIDEBAR_MIN_WIDTH = 240;
export const SIDEBAR_MAX_WIDTH = 420;
export const SIDEBAR_WIDTH_STEP = 8;
export const SIDEBAR_WIDTH_STEP_LARGE = 32;

const WIDTH_KEY = 'eggui.sidebarWidth';
const SECTIONS_KEY = 'eggui.sidebarSections';

export type SidebarSectionId = 'pinned' | 'projects' | 'recents';
export type SidebarSectionState = Record<SidebarSectionId, boolean>;

export const sidebarSectionIds: SidebarSectionId[] = ['pinned', 'projects', 'recents'];

export const defaultSidebarSections: SidebarSectionState = {
  pinned: true,
  projects: true,
  recents: true
};

type ReadableStorage = Pick<Storage, 'getItem'>;
type WritableStorage = Pick<Storage, 'setItem'>;

/** Access localStorage without throwing in restricted or sandboxed contexts. */
export function browserStorage(): Storage | null {
  try {
    return typeof localStorage === 'undefined' ? null : localStorage;
  } catch {
    return null;
  }
}

/** Clamp a width to the supported range; non-finite input falls back to the default. */
export function clampSidebarWidth(value: number): number {
  if (!Number.isFinite(value)) return SIDEBAR_DEFAULT_WIDTH;
  return Math.min(SIDEBAR_MAX_WIDTH, Math.max(SIDEBAR_MIN_WIDTH, Math.round(value)));
}

/** Read the persisted width. Any failure or out-of-range value degrades to the default/clamped width. */
export function readSidebarWidth(storage: ReadableStorage | null): number {
  if (!storage) return SIDEBAR_DEFAULT_WIDTH;
  try {
    const raw = storage.getItem(WIDTH_KEY);
    if (raw === null) return SIDEBAR_DEFAULT_WIDTH;
    const parsed = Number.parseInt(raw, 10);
    return Number.isFinite(parsed) ? clampSidebarWidth(parsed) : SIDEBAR_DEFAULT_WIDTH;
  } catch {
    return SIDEBAR_DEFAULT_WIDTH;
  }
}

/** Persist the clamped width. Storage failures keep the in-memory value for the session. */
export function writeSidebarWidth(storage: WritableStorage | null, width: number): void {
  if (!storage) return;
  try {
    storage.setItem(WIDTH_KEY, String(clampSidebarWidth(width)));
  } catch {
    /* The width still applies for this page. */
  }
}

/** Read the persisted collapsible-section state. Invalid or partial JSON falls back per key. */
export function readSidebarSections(storage: ReadableStorage | null): SidebarSectionState {
  const state: SidebarSectionState = { ...defaultSidebarSections };
  if (!storage) return state;
  try {
    const raw = storage.getItem(SECTIONS_KEY);
    if (!raw) return state;
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return state;
    for (const id of sidebarSectionIds) {
      const value = (parsed as Record<string, unknown>)[id];
      if (typeof value === 'boolean') state[id] = value;
    }
    return state;
  } catch {
    return state;
  }
}

/** Persist the section state. Failures are silent. */
export function writeSidebarSections(storage: WritableStorage | null, state: SidebarSectionState): void {
  if (!storage) return;
  try {
    const payload: SidebarSectionState = {
      pinned: state.pinned,
      projects: state.projects,
      recents: state.recents
    };
    storage.setItem(SECTIONS_KEY, JSON.stringify(payload));
  } catch {
    /* The section state still applies for this page. */
  }
}

/**
 * Apply the sidebar width through CSSOM so the resize path authors no inline
 * `style` attribute and `style-src 'self'` stays enforced.
 */
export function applySidebarWidth(width: number, root: HTMLElement | null = defaultRoot()): void {
  if (!root) return;
  root.style.setProperty('--sidebar-width', `${clampSidebarWidth(width)}px`);
}

function defaultRoot(): HTMLElement | null {
  return typeof document === 'undefined' ? null : document.documentElement;
}

/**
 * The number of recent conversations shown before "Show more".
 * The first slice loads at most 100 conversations and never paginates.
 */
export const RECENT_VISIBLE_LIMIT = 8;
export const RECENT_LOAD_LIMIT = 100;

export function visibleRecents<T>(items: T[], expanded: boolean, limit = RECENT_VISIBLE_LIMIT): T[] {
  if (expanded) return items;
  return items.slice(0, Math.max(0, limit));
}

/** Sidebar project expansion: last 5 chats, then ten more per step. */
export const PROJECT_CHAT_PREVIEW = 5;
export const PROJECT_CHAT_STEP = 10;
/** Project home page size for lazy loading. */
export const PROJECT_HOME_PAGE = 25;
