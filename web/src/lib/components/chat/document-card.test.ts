import { afterEach, describe, expect, it } from 'vitest';
import { cleanup, render } from '@testing-library/svelte';
import DocumentCard from './DocumentCard.svelte';
import type { DocumentPart } from '../../api';

afterEach(() => cleanup());

function part(overrides: Partial<DocumentPart> = {}): DocumentPart {
  return {
    type: 'document',
    attachment_id: 'att_1',
    library_asset_id: 'lib_1',
    name: 'status-report.docx',
    media_type: 'application/octet-stream',
    bytes: 2048,
    format: 'docx',
    title: 'Status report',
    warnings: [],
    ...overrides
  };
}

describe('DocumentCard', () => {
  it('renders the title, format, size and download action', () => {
    const { container, getByRole } = render(DocumentCard, { props: { part: part() } });
    expect(getByRole('region', { name: 'Generated document' })).toBeTruthy();
    expect(getByRole('heading', { name: 'Status report' })).toBeTruthy();
    expect(container.textContent).toContain('Word document');
    expect(container.textContent).toContain('2 KiB');
    expect(container.textContent).toContain('status-report.docx');
    const download = getByRole('link', { name: 'Download Status report' });
    expect(download.getAttribute('href')).toBe('/api/v1/attachments/att_1');
    expect(download.getAttribute('download')).toBe('status-report.docx');
    expect(getByRole('link', { name: 'Library' }).getAttribute('href'))
      .toBe('#/library?asset=lib_1');
  });

  it('shows warnings and hides the Library link when the asset is gone', () => {
    const { container, queryByRole } = render(DocumentCard, {
      props: {
        part: part({
          library_asset_id: null,
          warnings: ['tableView: a table was flattened', 'token_not_found: {{x}} was not present']
        })
      }
    });
    expect(queryByRole('link', { name: 'Library' })).toBeNull();
    expect(container.textContent).toContain('tableView: a table was flattened');
    expect(container.textContent).toContain('token_not_found');
  });

  it('renders every format without an icon error', () => {
    for (const format of ['docx', 'xlsx', 'pptx', 'md'] as const) {
      const { container, unmount } = render(DocumentCard, {
        props: { part: part({ format, name: `file.${format === 'md' ? 'md' : format}` }) }
      });
      expect(container.querySelector(`[data-format="${format}"]`)).toBeTruthy();
      unmount();
    }
  });
});
