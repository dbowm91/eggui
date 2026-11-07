import { describe, expect, it } from 'vitest';
import { renderMarkdown } from './markdown';
import type { WebEvidence } from './api';

function evidence(): WebEvidence {
  return {
    id: 'src_fixture_1',
    conversation_id: 'conversation',
    title: 'Fixture source',
    url: 'https://example.com/fixture',
    snippet: '',
    trust: 'external_untrusted',
    content_snapshot: null,
    snapshot_sha256: null,
    created_at_ms: 1,
    fetched_at_ms: null
  };
}

describe('markdown rendering', () => {
  it('renders headings, code copy controls, and MathML', () => {
    const html = renderMarkdown('# Heading\n\n```js\nalert(1)\n```\n\n$E=mc^2$');
    expect(html).toContain('<h1>Heading</h1>');
    expect(html).toContain('data-copy-code');
    expect(html).toContain('<math');
  });

  it('renders fenced code with a language header', () => {
    const html = renderMarkdown('```rust\nfn main() {}\n```');
    expect(html).toContain('class="code-block-head"');
    expect(html).toContain('>rust</span>');
  });

  it('wraps tables for horizontal scrolling', () => {
    const html = renderMarkdown('| Item | Value |\n| --- | --- |\n| one | two |');
    expect(html).toContain('<div class="table-wrap"><table>');
    expect(html).toMatch(/<\/table>\s*<\/div>/);
  });

  it('renders favicon citation bubbles for known evidence only', () => {
    const html = renderMarkdown('[source:src_fixture_1] and [source:invented_source]', [evidence()]);
    expect(html).toContain('class="citation"');
    expect(html).toContain('href="https://example.com/fixture"');
    expect(html).toContain('/api/v1/favicons?url=https%3A%2F%2Fexample.com%2Ffixture');
    expect(html).toContain('class="citation-title">Fixture source</span>');
    expect(html).not.toContain('>1</a>');
    expect(html).not.toContain('[source:invented_source]');
  });

  it('proxies remote Markdown images and keeps data images local', () => {
    const html = renderMarkdown('![remote](https://images.example/a.png)\n\n![local](data:image/png;base64,AA)');
    expect(html).toContain('src="/api/v1/images?url=https%3A%2F%2Fimages.example%2Fa.png"');
    expect(html).toContain('src="data:image/png;base64,AA"');
    expect(html).toContain('loading="lazy"');
  });

  it('removes executable HTML and javascript links', () => {
    const html = renderMarkdown('<script>alert(1)</script>\n\n<img src=x onerror=alert(1)>\n\n[bad](javascript:alert(1))');
    expect(html).not.toContain('<script');
    expect(html).not.toContain('src="x"');
    expect(html).not.toContain('href="javascript:');
  });
});
