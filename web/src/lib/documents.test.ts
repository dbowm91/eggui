import { describe, expect, it } from 'vitest';
import {
  documentDownloadUrl,
  documentFormatLabel,
  documentLibraryHref,
  documentMaxPerMessage,
  documentMaxWarnings,
  documentSizeLabel,
  documentsFromContent,
  parseDocumentPart
} from './documents';

function part(overrides: Record<string, unknown> = {}): Record<string, unknown> {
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

function content(...parts: unknown[]): string {
  return JSON.stringify(parts);
}

describe('parseDocumentPart', () => {
  it('parses a complete part and bounds its text', () => {
    expect(parseDocumentPart(part())).toEqual({
      type: 'document',
      attachment_id: 'att_1',
      library_asset_id: 'lib_1',
      name: 'status-report.docx',
      media_type: 'application/octet-stream',
      bytes: 2048,
      format: 'docx',
      title: 'Status report',
      warnings: []
    });
    expect(parseDocumentPart(part({ library_asset_id: null }))?.library_asset_id).toBeNull();
    expect(parseDocumentPart(part({ title: '  ' }))?.title).toBe('status-report.docx');
    expect(parseDocumentPart(part({ media_type: '' }))?.media_type).toBe('application/octet-stream');
    expect(parseDocumentPart(part({ format: 'DOCX' }))?.format).toBe('docx');
  });

  it('rejects a missing id, an unknown format and an oversized name', () => {
    expect(parseDocumentPart(part({ attachment_id: '  ' }))).toBeNull();
    expect(parseDocumentPart(part({ format: 'exe' }))).toBeNull();
    expect(parseDocumentPart(part({ format: '' }))).toBeNull();
    expect(parseDocumentPart(part({ name: 'x'.repeat(201) }))).toBeNull();
    expect(parseDocumentPart(part({ name: '  ' }))).toBeNull();
    expect(parseDocumentPart(part({ type: 'coding_artifact' }))).toBeNull();
    expect(parseDocumentPart(null)).toBeNull();
    expect(parseDocumentPart([])).toBeNull();
  });

  it('bounds warnings and drops non-strings and empties', () => {
    const warnings = Array.from({ length: documentMaxWarnings + 3 }, (_, index) => `warning ${index}`);
    warnings.push('x'.repeat(400));
    const parsed = parseDocumentPart(part({ warnings: [...warnings, 42, null, ''] }));
    expect(parsed?.warnings).toHaveLength(documentMaxWarnings);
    expect(parsed?.warnings[0]).toBe('warning 0');
  });

  it('bounds non-numeric bytes to zero', () => {
    expect(parseDocumentPart(part({ bytes: -1 }))?.bytes).toBe(0);
    expect(parseDocumentPart(part({ bytes: '12' }))?.bytes).toBe(0);
    expect(parseDocumentPart(part({ bytes: 12.9 }))?.bytes).toBe(12);
  });
});

describe('documentsFromContent', () => {
  it('extracts every distinct document part and drops duplicates', () => {
    const documents = documentsFromContent(content(
      { type: 'text', text: 'Answer' },
      part(),
      part({ attachment_id: 'att_2', format: 'xlsx', name: 'budget.xlsx' }),
      part()
    ));
    expect(documents.map(document => document.attachment_id)).toEqual(['att_1', 'att_2']);
  });

  it('caps the number of cards per message', () => {
    const parts = Array.from({ length: documentMaxPerMessage + 3 }, (_, index) =>
      part({ attachment_id: `att_${index}`, name: `file-${index}.docx` })
    );
    expect(documentsFromContent(content(...parts))).toHaveLength(documentMaxPerMessage);
  });

  it('returns an empty list for malformed content', () => {
    expect(documentsFromContent('not json')).toEqual([]);
    expect(documentsFromContent('{}')).toEqual([]);
    expect(documentsFromContent(content({ type: 'document' }))).toEqual([]);
  });
});

describe('document labels and links', () => {
  it('labels every format and sizes the card', () => {
    expect(documentFormatLabel('docx')).toBe('Word document');
    expect(documentFormatLabel('xlsx')).toBe('Excel workbook');
    expect(documentFormatLabel('pptx')).toBe('PowerPoint deck');
    expect(documentFormatLabel('md')).toBe('Markdown');
    expect(documentSizeLabel(2048)).toBe('2 KiB');
  });

  it('uses the existing attachment route and the Library focus link', () => {
    expect(documentDownloadUrl('a b')).toBe('/api/v1/attachments/a%20b');
    expect(documentLibraryHref('lib 1')).toBe('#/library?asset=lib%201');
  });
});
