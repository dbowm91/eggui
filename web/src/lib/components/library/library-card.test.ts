import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render } from '@testing-library/svelte';
import LibraryCard from './LibraryCard.svelte';
import type { LibraryAsset } from '../../api';

function asset(overrides: Partial<LibraryAsset> = {}): LibraryAsset {
  return {
    id: 'lib_1',
    attachment_id: 'a1',
    origin: 'uploaded',
    kind: 'text',
    title: 'notes.txt',
    source_conversation_id: null,
    source_conversation_title: null,
    source_message_id: null,
    source_run_id: null,
    favorite: false,
    saved_at_ms: 1,
    deleted_at_ms: null,
    name: 'notes.txt',
    media_type: 'text/plain',
    bytes: 5,
    sha256: 'a'.repeat(64),
    ...overrides
  };
}

afterEach(() => cleanup());

describe('LibraryCard', () => {
  it('renders hostile titles and filenames as text, never markup', () => {
    const { container } = render(LibraryCard, {
      asset: asset({
        title: '<img src=x onerror=alert(1)>',
        name: '<b>notes.txt</b>'
      }),
      onOpen: vi.fn(),
      onFavorite: vi.fn()
    });
    const title = container.querySelector('.library-card-title');
    expect(title?.textContent).toBe('<img src=x onerror=alert(1)>');
    expect(container.querySelector('b')).toBeNull();
    expect(container.querySelector('img')).toBeNull();
    expect(container.textContent).not.toContain('<b>');
  });

  it('uses the attachment id for the image preview and the filename as alt text', () => {
    const { container } = render(LibraryCard, {
      asset: asset({
        kind: 'image',
        media_type: 'image/png',
        name: '报告 <final>.png',
        title: 'Report image'
      }),
      onOpen: vi.fn(),
      onFavorite: vi.fn()
    });
    const image = container.querySelector('img.library-card-thumb');
    expect(image?.getAttribute('src')).toBe('/api/v1/attachments/a1');
    expect(image?.getAttribute('alt')).toBe('报告 <final>.png');
  });

  it('marks the deep-linked asset as focused', () => {
    const { container } = render(LibraryCard, {
      asset: asset(),
      focused: true,
      onOpen: vi.fn(),
      onFavorite: vi.fn()
    });
    const card = container.querySelector('.library-card');
    expect(card?.getAttribute('data-focused')).toBe('true');
    expect(card?.classList.contains('is-focused')).toBe(true);
    expect(container.querySelector('.library-card-open')?.getAttribute('aria-current')).toBe('true');
  });

  it('hides favorite actions in trash and exposes the favorite state', async () => {
    const onFavorite = vi.fn();
    const first = render(LibraryCard, {
      asset: asset({ favorite: true }),
      onOpen: vi.fn(),
      onFavorite
    });
    const button = first.container.querySelector('.library-favorite');
    expect(button?.getAttribute('aria-pressed')).toBe('true');
    expect(button?.getAttribute('aria-label')).toContain('Remove notes.txt from favorites');
    cleanup();

    const trashed = render(LibraryCard, {
      asset: asset({ deleted_at_ms: 10 }),
      onOpen: vi.fn(),
      onFavorite
    });
    expect(trashed.container.querySelector('.library-favorite')).toBeNull();
    expect(trashed.container.querySelector('.library-card')?.classList.contains('is-trashed')).toBe(true);
  });
});
