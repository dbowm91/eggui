import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import PageSources from './PageSources.svelte';
import type { PageSource } from '../../space-api';

afterEach(cleanup);

const source: PageSource = {
  page_id: 'page-1', kind: 'url', ref: 'https://example.test/source', label: 'Example source', added_at_ms: 1
};

describe('page sources', () => {
  it('lists declared sources and delegates removal', async () => {
    const onRemove = vi.fn().mockResolvedValue(true);
    render(PageSources, { props: {
      pageId: source.page_id, sources: [source], onAdd: vi.fn().mockResolvedValue(true), onRemove
    } });

    expect(screen.getByText('URL · Example source')).toBeTruthy();
    expect(screen.getByText(source.ref)).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: 'Remove source Example source' }));

    expect(onRemove).toHaveBeenCalledWith(source);
  });

  it('shows a validation error and does not submit an unsupported URL scheme', async () => {
    const onAdd = vi.fn().mockResolvedValue(true);
    render(PageSources, { props: {
      pageId: source.page_id, sources: [], onAdd, onRemove: vi.fn()
    } });

    await fireEvent.input(screen.getByRole('textbox', { name: 'Source URL' }), { target: { value: 'ftp://example.test/source' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Add source' }));

    expect(screen.getByRole('alert').textContent).toContain('http(s)');
    expect(onAdd).not.toHaveBeenCalled();
  });
});
