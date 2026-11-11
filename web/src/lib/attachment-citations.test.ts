import { describe, expect, it } from 'vitest';
import { rewriteAttachmentCitations } from './attachment-citations';

const attachments = [
  { attachment_id: 'a1', name: 'report.pdf' },
  { attachment_id: 'a2', name: 'budget [final].csv' }
];

describe('rewriteAttachmentCitations', () => {
  it('links a known alias with its page and file name', () => {
    expect(rewriteAttachmentCitations('The total is 42 [A1 p.2].', attachments)).toBe(
      'The total is 42 [report.pdf p.2](/api/v1/attachments/a1#page=2).'
    );
  });

  it('links a citation without a page to the attachment download', () => {
    expect(rewriteAttachmentCitations('See [A2].', attachments)).toBe(
      'See [budget \\[final\\].csv](/api/v1/attachments/a2).'
    );
  });

  it('leaves unknown aliases as text', () => {
    expect(rewriteAttachmentCitations('See [A9 p.3].', attachments)).toBe('See [A9 p.3].');
  });

  it('never rewrites inside a fenced code block', () => {
    const source = '```text\n[A1 p.2]\n```\nOutside [A1 p.2]';
    expect(rewriteAttachmentCitations(source, attachments)).toBe(
      '```text\n[A1 p.2]\n```\nOutside [report.pdf p.2](/api/v1/attachments/a1#page=2)'
    );
  });

  it('handles mixed known and unknown citations on one line', () => {
    expect(rewriteAttachmentCitations('[A1 p.1] and [A4 p.9]', attachments)).toBe(
      '[report.pdf p.1](/api/v1/attachments/a1#page=1) and [A4 p.9]'
    );
  });
});
