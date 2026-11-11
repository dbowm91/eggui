import { describe, expect, it } from 'vitest';
import { app } from './app-state.svelte';
import type { ConversationDetail } from './api';

describe('attachment usage part', () => {
  it('parses files, aliases and page spans', () => {
    const usage = app.messageAttachmentUsage(JSON.stringify([
      { type: 'text', text: 'The answer is 42. [A1 p.2]' },
      {
        type: 'attachment_usage',
        files: [
          { alias: 'A1', attachment_id: 'a1', name: 'report.pdf', page_start: 2, page_end: 3 },
          { alias: 'A2', attachment_id: 'a2', name: 'notes.txt', page_start: null, page_end: null }
        ]
      }
    ]));
    expect(usage?.files).toHaveLength(2);
    expect(usage?.files[0]).toEqual({
      alias: 'A1',
      attachment_id: 'a1',
      name: 'report.pdf',
      page_start: 2,
      page_end: 3
    });
    expect(usage?.files[1].page_start).toBeNull();
  });

  it('ignores malformed parts and caps the file list', () => {
    expect(app.messageAttachmentUsage('not json')).toBeNull();
    expect(app.messageAttachmentUsage(JSON.stringify([{ type: 'text', text: 'hi' }]))).toBeNull();
    const files = Array.from({ length: 12 }, (_, index) => ({
      alias: `A${index + 1}`,
      attachment_id: `a${index + 1}`,
      name: `file-${index}.txt`,
      page_start: null,
      page_end: null
    }));
    const usage = app.messageAttachmentUsage(JSON.stringify([
      { type: 'attachment_usage', files }
    ]));
    expect(usage?.files).toHaveLength(8);
  });
});

describe('attachment citations', () => {
  it('renders a known alias as a link labelled with the file name and page', () => {
    const html = app.renderMessage('The total is 42 [A1 p.2].', [
      { attachment_id: 'a1', name: 'report.pdf' }
    ]);
    expect(html).toContain('href="/api/v1/attachments/a1#page=2"');
    expect(html).toContain('report.pdf p.2');
  });

  it('leaves an unknown alias as text', () => {
    const html = app.renderMessage('See [A7 p.1].', [
      { attachment_id: 'a1', name: 'report.pdf' }
    ]);
    expect(html).toContain('[A7 p.1]');
    expect(html).not.toContain('/api/v1/attachments/a7');
  });
});


describe('research paper exports', () => {
  const primary = {
    type: 'research_paper',
    attachment_id: 'pdf-1',
    name: 'report.pdf',
    media_type: 'application/pdf',
    bytes: 2048,
    title: 'Report',
    cited_sources: 2,
    source_count: 4,
    verification: 'verified'
  };

  it('keeps the old primary-only shape when exports are absent', () => {
    const paper = app.messageResearchPaper(JSON.stringify([{ type: 'text', text: 'old' }, primary]));
    expect(paper?.attachment_id).toBe('pdf-1');
    expect(paper?.exports).toEqual([]);
  });

  it('parses valid exports, caps the list and ignores malformed entries', () => {
    const exports = [
      { format: 'pdf', attachment_id: 'pdf-1', name: 'report.pdf', media_type: 'application/pdf', bytes: 2048 },
      { format: 'markdown', attachment_id: 'md-1', name: 'report.md', media_type: 'text/plain', bytes: 512 },
      { format: 'markdown', attachment_id: '', name: 'missing-id.md', bytes: 1 },
      { format: 'markdown', attachment_id: 'md-2', name: '', bytes: 1 },
      { format: 'html', attachment_id: 'html-1', name: 'report.html', bytes: 'large' },
      null,
      ...Array.from({ length: 10 }, (_, index) => ({
        format: 'markdown',
        attachment_id: `extra-${index}`,
        name: `extra-${index}.md`,
        bytes: index
      }))
    ];
    const paper = app.messageResearchPaper(JSON.stringify([{ ...primary, exports }]));
    expect(paper?.exports).toHaveLength(8);
    expect(paper?.exports?.slice(0, 4)).toEqual([
      { format: 'pdf', attachment_id: 'pdf-1', name: 'report.pdf', media_type: 'application/pdf', bytes: 2048 },
      { format: 'markdown', attachment_id: 'md-1', name: 'report.md', media_type: 'text/plain', bytes: 512 },
      { format: 'html', attachment_id: 'html-1', name: 'report.html', bytes: 0 },
      { format: 'markdown', attachment_id: 'extra-0', name: 'extra-0.md', bytes: 0 }
    ]);
    expect(paper?.exports?.[4].attachment_id).toBe('extra-1');
  });

  it('returns null when no research paper part exists', () => {
    expect(app.messageResearchPaper(JSON.stringify([{ type: 'text', text: 'plain' }]))).toBeNull();
    expect(app.messageResearchPaper('not json')).toBeNull();
  });
});


describe('branch attachment aliases', () => {
  it('includes a generated research paper in the same order as the server manifest', () => {
    const previous = app.conversationDetail;
    app.conversationDetail = {
      messages: [
        {
          id: 'm1',
          conversation_id: 'c1',
          branch_id: 'b1',
          parent_id: null,
          role: 'user',
          content_json: JSON.stringify([
            { type: 'text', text: 'read this' },
            { type: 'attachment', attachment_id: 'a1', name: 'report.pdf', media_type: 'application/pdf' }
          ]),
          created_at_ms: 1
        },
        {
          id: 'm2',
          conversation_id: 'c1',
          branch_id: 'b1',
          parent_id: 'm1',
          role: 'assistant',
          content_json: JSON.stringify([
            { type: 'text', text: 'generated' },
            { type: 'research_paper', attachment_id: 'paper1', name: 'paper.pdf', media_type: 'application/pdf' }
          ]),
          created_at_ms: 2
        }
      ]
    } as unknown as ConversationDetail;
    expect(app.branchAttachments().map(item => item.attachment_id)).toEqual(['a1', 'paper1']);
    app.conversationDetail = previous;
  });
});
