import { describe, expect, it } from 'vitest';
import { downloadUrl, parseAttachmentHref, viewerModeFor, viewerUrl } from './document-viewer';

describe('document viewer helpers', () => {
  it('offers the PDF and Markdown allowlist case-insensitively', () => {
    expect(viewerModeFor('REPORT.PDF', 'application/pdf')).toBe('pdf');
    expect(viewerModeFor('report.pdf', 'text/plain')).toBe('pdf');
    expect(viewerModeFor('notes.MD', 'text/plain')).toBe('markdown');
    expect(viewerModeFor('notes.MARKDOWN', 'application/octet-stream')).toBe('markdown');
    expect(viewerModeFor('notes', 'text/markdown')).toBe('markdown');
    expect(viewerModeFor('notes.txt', 'text/plain')).toBeNull();
  });

  it('builds same-origin view and download URLs', () => {
    expect(viewerUrl('att_1')).toBe('/api/v1/attachments/att_1/view');
    expect(viewerUrl('att_1', 3)).toBe('/api/v1/attachments/att_1/view#page=3');
    expect(downloadUrl('a/b')).toBe('/api/v1/attachments/a%2Fb');
  });

  it('parses only valid same-origin attachment hrefs and positive page fragments', () => {
    expect(parseAttachmentHref('/api/v1/attachments/att_1#page=3')).toEqual({ id: 'att_1', page: 3 });
    expect(parseAttachmentHref('/api/v1/attachments/att%5F1')).toEqual({ id: 'att_1', page: null });
    expect(parseAttachmentHref('/api/v1/attachments/att_1#page=0')).toBeNull();
    expect(parseAttachmentHref('/api/v1/attachments/att_1#page=abc')).toBeNull();
    expect(parseAttachmentHref('/api/v1/attachments/%22att_1%22#page=3')).toBeNull();
    expect(parseAttachmentHref('/api/v1/attachments/%E0%A4%A#page=3')).toBeNull();
    expect(parseAttachmentHref('https://elsewhere.example/api/v1/attachments/att_1#page=3')).toBeNull();
  });
});
