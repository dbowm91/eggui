import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('./api', async importOriginal => {
  const actual = await importOriginal<typeof import('./api')>();
  return {
    ...actual,
    deleteAttachment: vi.fn()
  };
});

import * as api from './api';
import { app } from './app-state.svelte';
import type { LibraryAsset } from './api';

function asset(overrides: Partial<LibraryAsset> = {}): LibraryAsset {
  return {
    id: 'lib_1',
    attachment_id: 'a1',
    origin: 'uploaded',
    kind: 'spreadsheet',
    title: 'Rows.csv',
    source_conversation_id: null,
    source_conversation_title: null,
    source_message_id: null,
    source_run_id: null,
    favorite: false,
    saved_at_ms: 1,
    deleted_at_ms: null,
    name: 'Rows.csv',
    media_type: 'text/csv',
    bytes: 5,
    sha256: 'a'.repeat(64),
    ...overrides
  };
}

beforeEach(() => {
  app.selectedConversationId = '';
  app.pendingAttachments = [];
  localStorage.clear();
  vi.mocked(api.deleteAttachment).mockReset();
});

afterEach(() => {
  app.selectedConversationId = '';
  app.pendingAttachments = [];
  localStorage.clear();
  vi.restoreAllMocks();
});

describe('Library attachment chips', () => {
  it('adds saved files with the Library source and no upload', () => {
    app.addLibraryAttachments([asset()]);
    expect(app.pendingAttachments).toEqual([
      {
        id: 'a1',
        name: 'Rows.csv',
        media_type: 'text/csv',
        bytes: 5,
        sha256: 'a'.repeat(64),
        source: 'library'
      }
    ]);
    expect(JSON.parse(localStorage.getItem('eggui.attachments.draft') ?? '[]')).toHaveLength(1);
  });

  it('does not duplicate an attachment that is already attached', () => {
    app.addLibraryAttachments([asset()]);
    app.addLibraryAttachments([asset({ id: 'lib_2' })]);
    expect(app.pendingAttachments).toHaveLength(1);
  });

  it('stops at the eight-file message limit', () => {
    app.pendingAttachments = Array.from({ length: 7 }, (_, index) => ({
      id: `old-${index}`,
      name: `old-${index}.txt`,
      media_type: 'text/plain',
      bytes: 1,
      sha256: 'a'.repeat(64),
      source: 'upload' as const
    }));
    app.addLibraryAttachments([asset(), asset({ id: 'lib_2', attachment_id: 'a2' })]);
    expect(app.pendingAttachments).toHaveLength(8);
    expect(app.pendingAttachments[7].id).toBe('a1');
  });

  it('removing a Library chip never deletes the saved attachment', async () => {
    app.addLibraryAttachments([asset()]);
    await app.removePendingAttachment('a1');
    expect(api.deleteAttachment).not.toHaveBeenCalled();
    expect(app.pendingAttachments).toHaveLength(0);
  });

  it('treats a 409 from an older draft chip as already saved', async () => {
    app.pendingAttachments = [{
      id: 'legacy',
      name: 'legacy.csv',
      media_type: 'text/csv',
      bytes: 3,
      sha256: 'b'.repeat(64)
    }];
    vi.mocked(api.deleteAttachment).mockRejectedValue(
      new api.ApiRequestError(409, 'attachment_in_use', 'This file is saved in Library.')
    );
    await app.removePendingAttachment('legacy');
    expect(app.pendingAttachments).toHaveLength(0);
  });

  it('keeps a real delete failure visible and the chip in place', async () => {
    app.pendingAttachments = [{
      id: 'upload',
      name: 'upload.csv',
      media_type: 'text/csv',
      bytes: 3,
      sha256: 'c'.repeat(64),
      source: 'upload'
    }];
    vi.mocked(api.deleteAttachment).mockRejectedValue(new Error('Storage is unavailable.'));
    await app.removePendingAttachment('upload');
    expect(app.pendingAttachments).toHaveLength(1);
  });

  it('use in chat attaches the file to the selected conversation', async () => {
    app.selectedConversationId = 'c1';
    await app.useLibraryAsset(asset());
    expect(app.pendingAttachments).toHaveLength(1);
    expect(app.pendingAttachments[0].source).toBe('library');
    expect(window.location.hash).toBe('#/chat/c1');
    expect(JSON.parse(localStorage.getItem('eggui.attachments.c1') ?? '[]')).toHaveLength(1);
  });

  it('use in chat without a conversation starts a blank composer', async () => {
    await app.useLibraryAsset(asset());
    expect(app.pendingAttachments).toHaveLength(1);
    expect(app.selectedConversationId).toBe('');
    expect(window.location.hash).toBe('#/chat');
    expect(JSON.parse(localStorage.getItem('eggui.attachments.draft') ?? '[]')).toHaveLength(1);
  });
});
