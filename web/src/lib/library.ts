// Pure view helpers shared by the page, the detail drawer and
// the composer's "Add from library" dialog.

import type {
  Attachment,
  LibraryAsset,
  LibraryKind,
  LibraryOrigin,
  LibraryQuery,
  LibraryStorage
} from './api';
import { formatAbsoluteTimestamp, formatBytes } from './format';

export type LibraryKindFilter = 'all' | LibraryKind;
export type LibraryOriginFilter = 'all' | LibraryOrigin;

export type LibraryView = {
  query: string;
  kind: LibraryKindFilter;
  origin: LibraryOriginFilter;
  favorite: boolean;
  trashed: boolean;
};

export const LIBRARY_KIND_FILTERS: { value: LibraryKindFilter; label: string }[] = [
  { value: 'all', label: 'All' },
  { value: 'image', label: 'Images' },
  { value: 'pdf', label: 'PDFs' },
  { value: 'document', label: 'Documents' },
  { value: 'spreadsheet', label: 'Spreadsheets' },
  { value: 'presentation', label: 'Presentations' },
  { value: 'text', label: 'Text' },
  { value: 'other', label: 'Other' }
];

export const LIBRARY_PAGE_SIZE = 24;

export function emptyLibraryView(): LibraryView {
  return { query: '', kind: 'all', origin: 'all', favorite: false, trashed: false };
}

export function libraryQuery(view: LibraryView, offset = 0, limit = LIBRARY_PAGE_SIZE): LibraryQuery {
  const query: LibraryQuery = { limit, offset };
  const text = view.query.trim();
  if (text) query.query = text;
  if (view.kind !== 'all') query.kind = view.kind;
  if (view.origin !== 'all') query.origin = view.origin;
  if (view.favorite) query.favorite = true;
  if (view.trashed) query.trashed = true;
  return query;
}

/** Filters that turn an empty grid into "no results" instead of "empty Library". */
export function viewIsFiltered(view: LibraryView): boolean {
  return Boolean(view.query.trim()) || view.kind !== 'all' || view.origin !== 'all' || view.favorite;
}

export function libraryKindLabel(kind: LibraryKind): string {
  switch (kind) {
    case 'image':
      return 'Image';
    case 'pdf':
      return 'PDF';
    case 'document':
      return 'Document';
    case 'spreadsheet':
      return 'Spreadsheet';
    case 'presentation':
      return 'Presentation';
    case 'text':
      return 'Text';
    default:
      return 'File';
  }
}

export function libraryOriginLabel(origin: LibraryOrigin): string {
  return origin === 'generated' ? 'Generated' : 'Uploaded';
}

export type LibrarySourceChatState = 'linked' | 'deleted' | 'none';

/** Whether a Library asset still has a source chat to open. */
export function librarySourceChatState(asset: LibraryAsset): LibrarySourceChatState {
  if (asset.source_conversation_id) return 'linked';
  if (asset.origin === 'generated' || asset.source_message_id || asset.source_run_id) return 'deleted';
  return 'none';
}

export function libraryAssetMeta(asset: LibraryAsset): string {
  return `${libraryKindLabel(asset.kind)} · ${formatBytes(asset.bytes)}`;
}

export function librarySavedLabel(asset: LibraryAsset): string {
  return `Saved ${formatAbsoluteTimestamp(asset.saved_at_ms)}`;
}

/** Only raster images render as an image; every other kind stays a file card. */
export function libraryAssetIsImage(asset: LibraryAsset): boolean {
  return asset.kind === 'image' && /^image\/(png|jpeg|gif|webp)$/.test(asset.media_type);
}

/**
 * The composer chip for a saved file. The bytes are referenced by attachment
 * id; nothing is copied or re-uploaded.
 */
export function libraryAttachment(asset: LibraryAsset): Attachment {
  return {
    id: asset.attachment_id,
    name: asset.name,
    media_type: asset.media_type,
    bytes: asset.bytes,
    sha256: asset.sha256,
    source: 'library'
  };
}

export const maxLibraryComposerFiles = 8;

/** How many selected assets still fit in the composer. */
export function libraryRemainingSlots(pendingCount: number): number {
  return Math.max(0, maxLibraryComposerFiles - pendingCount);
}

export function librarySelectionOverflows(pendingCount: number, selectedCount: number): boolean {
  return selectedCount > libraryRemainingSlots(pendingCount);
}

export function libraryStorageRows(storage: LibraryStorage): { label: string; value: string }[] {
  return [
    { label: 'Library files', value: `${storage.library_objects.toLocaleString()}` },
    { label: 'Library size', value: formatBytes(storage.library_bytes) },
    { label: 'In trash', value: formatBytes(storage.trash_bytes) },
    { label: 'All attachment objects', value: `${storage.store_objects.toLocaleString()} of ${storage.limit_objects.toLocaleString()}` },
    { label: 'All attachment bytes', value: `${formatBytes(storage.store_bytes)} of ${formatBytes(storage.limit_bytes)}` }
  ];
}

export function libraryStorageFull(storage: LibraryStorage): boolean {
  return storage.store_bytes >= storage.limit_bytes || storage.store_objects >= storage.limit_objects;
}
