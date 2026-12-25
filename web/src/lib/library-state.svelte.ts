// Page state: server-side search/filter/pagination, storage
// numbers and direct uploads. No conversation is required to use Library.

import {
  ApiRequestError,
  emptyLibraryTrash,
  libraryAsset as fetchLibraryAsset,
  libraryAssets,
  libraryStorage,
  patchLibraryAsset as patchFavoriteApi,
  purgeLibraryAsset,
  restoreLibraryAsset,
  saveLibraryAsset,
  trashLibraryAsset,
  uploadAttachment,
  type LibraryAsset,
  type LibraryStorage
} from './api';
import {
  LIBRARY_PAGE_SIZE,
  emptyLibraryView,
  libraryQuery,
  libraryRemainingSlots,
  viewIsFiltered,
  type LibraryView
} from './library';
import { toasts } from './toasts.svelte';

export const libraryUploadConcurrency = 3;
export const libraryUploadLimitBytes = 25 * 1024 * 1024;

export type LibraryUpload = {
  id: string;
  name: string;
  percent: number;
  status: 'uploading' | 'failed';
  error?: string;
};

function messageOf(cause: unknown, fallback: string): string {
  return cause instanceof Error && cause.message ? cause.message : fallback;
}

function uploadId(): string {
  return typeof crypto.randomUUID === 'function'
    ? crypto.randomUUID()
    : `library-upload-${Date.now()}-${Math.random().toString(16).slice(2)}`;
}

class LibraryState {
  assets = $state<LibraryAsset[]>([]);
  storage = $state<LibraryStorage | null>(null);
  view = $state<LibraryView>(emptyLibraryView());
  loading = $state(false);
  loadingMore = $state(false);
  error = $state('');
  hasMore = $state(false);
  selectedId = $state<string | null>(null);
  /** A deep-link target fetched outside the loaded pages; keeps detail visible. */
  selectedAsset = $state<LibraryAsset | null>(null);
  busyId = $state('');
  uploads = $state<LibraryUpload[]>([]);
  /** The `?asset=` deep-link focus; the matched row is highlighted. */
  focusId = $state<string | null>(null);
  /** A focus id the server does not know. Neutral, never an error. */
  focusMissing = $state(false);
  focusBusy = $state(false);
  private focusToken = 0;
  private requestToken = 0;
  /** Invalidates in-flight uploads when the workspace is torn down. */
  private uploadGeneration = 0;

  get selected(): LibraryAsset | null {
    return (
      this.assets.find(asset => asset.id === this.selectedId) ??
      (this.selectedAsset && this.selectedAsset.id === this.selectedId ? this.selectedAsset : null)
    );
  }

  /**
   * Drop workspace-owned state on sign-out. Bumping the request and focus
   * tokens invalidates in-flight loads and focus walks, and the upload
   * generation keeps an older account's upload from landing in the next one.
   */
  reset(): void {
    this.requestToken += 1;
    this.focusToken += 1;
    this.uploadGeneration += 1;
    this.assets = [];
    this.storage = null;
    this.view = emptyLibraryView();
    this.loading = false;
    this.loadingMore = false;
    this.error = '';
    this.hasMore = false;
    this.selectedId = null;
    this.selectedAsset = null;
    this.busyId = '';
    this.uploads = [];
    this.focusId = null;
    this.focusMissing = false;
    this.focusBusy = false;
  }

  get filtered(): boolean {
    return viewIsFiltered(this.view);
  }

  get uploading(): boolean {
    return this.uploads.some(upload => upload.status === 'uploading');
  }

  async load(): Promise<void> {
    const token = ++this.requestToken;
    this.loading = true;
    this.error = '';
    try {
      const [assets, storage] = await Promise.all([
        libraryAssets(libraryQuery(this.view, 0)),
        libraryStorage().catch(() => null)
      ]);
      if (token !== this.requestToken) return;
      this.assets = assets;
      this.hasMore = assets.length >= LIBRARY_PAGE_SIZE;
      if (storage) this.storage = storage;
      // Once the loaded pages carry the pinned row, the list is the source of truth.
      if (this.selectedAsset && assets.some(asset => asset.id === this.selectedAsset?.id)) {
        this.selectedAsset = null;
      }
      if (this.selectedId && !assets.some(asset => asset.id === this.selectedId)) {
        if (!this.selectedAsset || this.selectedAsset.id !== this.selectedId) this.selectedId = null;
      }
    } catch (cause) {
      if (token !== this.requestToken) return;
      this.error = messageOf(cause, 'Library could not be loaded.');
    } finally {
      if (token === this.requestToken) this.loading = false;
    }
  }

  async loadMore(): Promise<void> {
    if (this.loadingMore || !this.hasMore) return;
    const token = this.requestToken;
    this.loadingMore = true;
    try {
      const page = await libraryAssets(libraryQuery(this.view, this.assets.length));
      if (token !== this.requestToken) return;
      this.assets = [...this.assets, ...page];
      this.hasMore = page.length >= LIBRARY_PAGE_SIZE;
    } catch (cause) {
      if (token === this.requestToken) {
        toasts.error(messageOf(cause, 'More Library files could not be loaded.'));
      }
    } finally {
      if (token === this.requestToken) this.loadingMore = false;
    }
  }

  async setView(patch: Partial<LibraryView>): Promise<void> {
    this.view = { ...this.view, ...patch };
    this.selectedId = null;
    this.selectedAsset = null;
    this.clearFocus();
    await this.load();
  }

  select(id: string | null): void {
    this.selectedId = id;
    // A pinned target survives only while it stays the selection and is still
    // outside the loaded rows; selecting any other file drops it.
    if (!id || this.selectedAsset?.id !== id || this.assets.some(asset => asset.id === id)) {
      this.selectedAsset = null;
    }
    if (id !== this.focusId) this.clearFocus();
  }

  /**
   * Focus one saved file from `#/library?asset=<id>`. The id is
   * resolved by the server first, so filters and pagination cannot hide it and
   * an unknown id becomes the neutral "not found" state instead of a 500.
   */
  async focusAsset(id: string): Promise<void> {
    const target = id.trim();
    if (!target) {
      this.clearFocus();
      return;
    }
    const token = ++this.focusToken;
    this.focusId = target;
    this.focusMissing = false;
    this.focusBusy = true;
    try {
      const asset = await fetchLibraryAsset(target);
      if (token !== this.focusToken) return;
      // A trashed asset is only visible in the trash view.
      this.view = { ...emptyLibraryView(), trashed: Boolean(asset.deleted_at_ms) };
      this.selectedId = null;
      this.selectedAsset = null;
      await this.load();
      if (token !== this.focusToken) return;
      // Walk pages only as far as needed; the first page covers the common case.
      let pages = 0;
      while (!this.assets.some(item => item.id === asset.id) && this.hasMore && pages < 8) {
        pages += 1;
        await this.loadMore();
        if (token !== this.focusToken) return;
      }
      // The server already resolved this row. When the walk stops short of it,
      // pin the fetched asset so the detail panel still opens instead of nothing.
      this.selectedAsset = this.assets.some(item => item.id === asset.id) ? null : asset;
      this.selectedId = asset.id;
      this.focusMissing = false;
    } catch (cause) {
      if (token !== this.focusToken) return;
      if (cause instanceof ApiRequestError && cause.status === 404) {
        this.selectedId = null;
        this.selectedAsset = null;
        this.focusMissing = true;
      } else {
        this.error = messageOf(cause, 'The requested Library file could not be opened.');
      }
    } finally {
      if (token === this.focusToken) this.focusBusy = false;
    }
  }

  /** Drop the deep-link highlight without touching the current selection. */
  clearFocus(): void {
    this.focusToken += 1;
    this.focusId = null;
    this.focusMissing = false;
    this.focusBusy = false;
  }

  async toggleFavorite(asset: LibraryAsset, favorite: boolean): Promise<void> {
    this.busyId = asset.id;
    try {
      const updated = await patchFavoriteApi(asset.id, { favorite });
      if (this.view.favorite && !updated.favorite) {
        this.assets = this.assets.filter(item => item.id !== updated.id);
      } else {
        this.assets = this.assets.map(item => item.id === updated.id ? updated : item);
      }
      if (this.selectedAsset?.id === updated.id) this.selectedAsset = updated;
    } catch (cause) {
      toasts.error(messageOf(cause, 'The favorite could not be changed.'));
    } finally {
      this.busyId = '';
    }
  }

  async trash(id: string): Promise<void> {
    this.busyId = id;
    try {
      await trashLibraryAsset(id);
      this.selectedId = null;
      this.selectedAsset = null;
      await this.load();
      toasts.success('Moved to trash. Files stay until you delete them forever or after 30 days.');
    } catch (cause) {
      toasts.error(messageOf(cause, 'The file could not be moved to trash.'));
    } finally {
      this.busyId = '';
    }
  }

  async restore(id: string): Promise<void> {
    this.busyId = id;
    try {
      await restoreLibraryAsset(id);
      this.selectedId = null;
      this.selectedAsset = null;
      await this.load();
      toasts.success('Restored to Library.');
    } catch (cause) {
      toasts.error(messageOf(cause, 'The file could not be restored.'));
    } finally {
      this.busyId = '';
    }
  }

  async purge(id: string): Promise<void> {
    this.busyId = id;
    try {
      await purgeLibraryAsset(id);
      this.selectedId = null;
      this.selectedAsset = null;
      await this.load();
      toasts.success('Deleted forever.');
    } catch (cause) {
      toasts.error(messageOf(cause, 'The file could not be deleted.'));
    } finally {
      this.busyId = '';
    }
  }

  async emptyTrash(): Promise<void> {
    try {
      const result = await emptyLibraryTrash();
      await this.load();
      toasts.success(
        result.purged === 0
          ? 'Trash is already empty.'
          : `Deleted ${result.purged} file${result.purged === 1 ? '' : 's'} forever.`
      );
    } catch (cause) {
      toasts.error(messageOf(cause, 'Trash could not be emptied.'));
    }
  }

  async refreshStorage(): Promise<void> {
    try {
      this.storage = await libraryStorage();
    } catch {
      /* The dialog offers a retry; a stale number is never invented. */
    }
  }

  dismissUpload(id: string): void {
    this.uploads = this.uploads.filter(upload => upload.id !== id);
  }

  private updateUpload(id: string, patch: Partial<LibraryUpload>): void {
    this.uploads = this.uploads.map(upload => upload.id === id ? { ...upload, ...patch } : upload);
  }

  /**
   * Upload then save. The attachment row is created by the attachment client; the
   * Library save references it, so no bytes are copied. A save failure keeps
   * the error visible and relies on the attachment GC for the orphaned upload.
   */
  private async uploadOne(file: File): Promise<void> {
    const generation = this.uploadGeneration;
    const id = uploadId();
    this.uploads = [...this.uploads, { id, name: file.name, percent: 0, status: 'uploading' }];
    try {
      const attachment = await uploadAttachment(file, {
        onProgress: percent => {
          if (generation === this.uploadGeneration) {
            this.updateUpload(id, { percent: Math.min(percent, 95) });
          }
        }
      });
      if (generation !== this.uploadGeneration) return;
      this.updateUpload(id, { percent: 97 });
      await saveLibraryAsset(attachment.id);
      if (generation !== this.uploadGeneration) return;
      this.uploads = this.uploads.filter(upload => upload.id !== id);
      await this.load();
    } catch (cause) {
      if (generation !== this.uploadGeneration) return;
      this.updateUpload(id, { status: 'failed', error: messageOf(cause, 'The file could not be saved.') });
    }
  }

  async uploadFiles(files: FileList | File[]): Promise<void> {
    const generation = this.uploadGeneration;
    const accepted: File[] = [];
    for (const file of Array.from(files)) {
      if (file.size === 0) {
        toasts.warning(`${file.name} is empty. Choose a file that contains data.`);
        continue;
      }
      if (file.size > libraryUploadLimitBytes) {
        toasts.warning(`${file.name} is larger than the 25 MiB limit.`);
        continue;
      }
      accepted.push(file);
    }
    let cursor = 0;
    const workers = Array.from(
      { length: Math.min(libraryUploadConcurrency, accepted.length) },
      async () => {
        while (cursor < accepted.length) {
          const file = accepted[cursor];
          cursor += 1;
          await this.uploadOne(file);
        }
      }
    );
    await Promise.all(workers);
    if (generation === this.uploadGeneration) await this.refreshStorage();
  }

  /** Remaining composer slots for the "Use in chat" action. */
  remainingComposerSlots(pendingCount: number): number {
    return libraryRemainingSlots(pendingCount);
  }
}

export const libraryState = new LibraryState();
