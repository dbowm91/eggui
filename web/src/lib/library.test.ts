import { describe, expect, it } from 'vitest';
import {
  LIBRARY_KIND_FILTERS,
  emptyLibraryView,
  libraryAssetIsImage,
  libraryAssetMeta,
  libraryAttachment,
  libraryKindLabel,
  libraryOriginLabel,
  librarySourceChatState,
  libraryQuery,
  libraryRemainingSlots,
  librarySelectionOverflows,
  libraryStorageFull,
  libraryStorageRows,
  viewIsFiltered,
  type LibraryView
} from './library';
import type { LibraryAsset, LibraryStorage } from './api';

function asset(overrides: Partial<LibraryAsset> = {}): LibraryAsset {
  return {
    id: 'lib_1',
    attachment_id: 'a1',
    origin: 'uploaded',
    kind: 'spreadsheet',
    title: 'Rows.csv',
    source_conversation_id: 'c1',
    source_conversation_title: 'Research chat',
    source_message_id: 'm1',
    source_run_id: null,
    favorite: false,
    saved_at_ms: 1_700_000_000_000,
    deleted_at_ms: null,
    name: 'Rows.csv',
    media_type: 'text/csv',
    bytes: 2048,
    sha256: 'a'.repeat(64),
    ...overrides
  };
}

describe('library view serialization', () => {
  it('sends only the active filters and a bounded page', () => {
    const view = emptyLibraryView();
    expect(libraryQuery(view, 0)).toEqual({ limit: 24, offset: 0 });
    const filtered: LibraryView = {
      query: '  résumé  ',
      kind: 'pdf',
      origin: 'generated',
      favorite: true,
      trashed: false
    };
    expect(libraryQuery(filtered, 48)).toEqual({
      query: 'résumé',
      kind: 'pdf',
      origin: 'generated',
      favorite: true,
      limit: 24,
      offset: 48
    });
    expect(libraryQuery({ ...view, trashed: true }, 0).trashed).toBe(true);
  });

  it('distinguishes an empty Library from no matching files', () => {
    expect(viewIsFiltered(emptyLibraryView())).toBe(false);
    expect(viewIsFiltered({ ...emptyLibraryView(), query: 'x' })).toBe(true);
    expect(viewIsFiltered({ ...emptyLibraryView(), kind: 'image' })).toBe(true);
    expect(viewIsFiltered({ ...emptyLibraryView(), favorite: true })).toBe(true);
    expect(viewIsFiltered({ ...emptyLibraryView(), trashed: true })).toBe(false);
  });

  it('labels every kind and origin', () => {
    expect(LIBRARY_KIND_FILTERS.map(option => option.value)).toEqual([
      'all',
      'image',
      'pdf',
      'document',
      'spreadsheet',
      'presentation',
      'text',
      'other'
    ]);
    expect(libraryKindLabel('pdf')).toBe('PDF');
    expect(libraryKindLabel('other')).toBe('File');
    expect(libraryOriginLabel('generated')).toBe('Generated');
    expect(libraryOriginLabel('uploaded')).toBe('Uploaded');
    expect(libraryAssetMeta(asset())).toContain('Spreadsheet');
  });

  it('classifies linked, deleted and direct-upload source chats', () => {
    expect(librarySourceChatState(asset())).toBe('linked');
    expect(librarySourceChatState(asset({
      origin: 'uploaded',
      source_conversation_id: null,
      source_conversation_title: null,
      source_message_id: null,
      source_run_id: null
    }))).toBe('none');
    expect(librarySourceChatState(asset({
      origin: 'generated',
      source_conversation_id: null,
      source_conversation_title: null,
      source_message_id: null,
      source_run_id: null
    }))).toBe('deleted');
    expect(librarySourceChatState(asset({
      origin: 'uploaded',
      source_conversation_id: null,
      source_conversation_title: null,
      source_message_id: 'm1',
      source_run_id: null
    }))).toBe('deleted');
    expect(librarySourceChatState(asset({
      origin: 'uploaded',
      source_conversation_id: null,
      source_conversation_title: null,
      source_message_id: null,
      source_run_id: 'r1'
    }))).toBe('deleted');
  });
});

describe('library assets in the composer', () => {
  it('references the attachment id with the Library chip source', () => {
    const chip = libraryAttachment(asset());
    expect(chip).toEqual({
      id: 'a1',
      name: 'Rows.csv',
      media_type: 'text/csv',
      bytes: 2048,
      sha256: 'a'.repeat(64),
      source: 'library'
    });
  });

  it('respects the eight-file limit', () => {
    expect(libraryRemainingSlots(0)).toBe(8);
    expect(libraryRemainingSlots(7)).toBe(1);
    expect(libraryRemainingSlots(9)).toBe(0);
    expect(librarySelectionOverflows(7, 1)).toBe(false);
    expect(librarySelectionOverflows(7, 2)).toBe(true);
  });
});

describe('library display and storage', () => {
  it('only treats a raster image kind as an image preview', () => {
    expect(libraryAssetIsImage(asset({ kind: 'image', media_type: 'image/png' }))).toBe(true);
    expect(libraryAssetIsImage(asset({ kind: 'image', media_type: 'image/svg+xml' }))).toBe(false);
    expect(libraryAssetIsImage(asset({ kind: 'pdf', media_type: 'application/pdf' }))).toBe(false);
  });

  it('reports Library and all-attachment numbers separately', () => {
    const storage: LibraryStorage = {
      library_bytes: 2048,
      trash_bytes: 1024,
      library_objects: 3,
      store_bytes: 4096,
      store_objects: 4,
      limit_bytes: 1024 * 1024 * 1024,
      limit_objects: 512
    };
    const rows = libraryStorageRows(storage);
    expect(rows.map(row => row.label)).toEqual([
      'Library files',
      'Library size',
      'In trash',
      'All attachment objects',
      'All attachment bytes'
    ]);
    expect(rows[2].value).toBe('1 KiB');
    expect(rows[3].value).toBe('4 of 512');
    expect(libraryStorageFull(storage)).toBe(false);
    expect(libraryStorageFull({ ...storage, store_objects: 512 })).toBe(true);
  });
});
