import { describe, expect, it } from 'vitest';
import { inlineMarkdownFromHtml, renderInlineMarkdown, renderMarkdown, renderMarkdownDocument } from './markdown';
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

  it('renders document Markdown with relative resources and unsafe links inert', () => {
    const html = renderMarkdownDocument([
      '![relative](../image.png)',
      '[relative](../next)',
      '[unsafe](javascript:alert(1))',
      '[external](https://example.com)',
      '<script>alert(1)</script>',
      '<img src=x onerror=alert(1)>'
    ].join('\n\n'));
    const documentFragment = document.createElement('div');
    documentFragment.innerHTML = html;
    expect(documentFragment.querySelector('script')).toBeNull();
    expect(documentFragment.querySelector('img')?.hasAttribute('src')).toBe(false);
    const links = Array.from(documentFragment.querySelectorAll('a'));
    expect(links.find(link => link.textContent === 'relative')?.hasAttribute('href')).toBe(false);
    expect(links.find(link => link.textContent === 'unsafe')).toBeUndefined();
    expect(html).not.toContain('href="javascript:');
    const external = links.find(link => link.textContent === 'external');
    expect(external?.getAttribute('href')).toBe('https://example.com');
    expect(external?.getAttribute('target')).toBe('_blank');
    expect(external?.getAttribute('rel')).toBe('noopener noreferrer');
  });

  it('unwraps unsafe inline link schemes and preserves safe http(s)/relative links', () => {
    const markdown = inlineMarkdownFromHtml('<a href="javascript:alert(1)">bad</a> and <a href="https://example.com/x">good</a> and <a href="/docs">docs</a> and <a href="data:text/html,hi">data</a>');
    expect(markdown).toBe('bad and [good](https://example.com/x) and [docs](/docs) and data');
  });

  it('round-trips inline code containing literal backticks and edge spaces', () => {
    const markdown = inlineMarkdownFromHtml('<code>`</code> <code>a`b</code> <code>  spaced  </code>');
    expect(markdown).toBe('`` ` `` ``a`b`` `   spaced   `');
    const container = document.createElement('div');
    container.innerHTML = renderInlineMarkdown(markdown);
    const codes = Array.from(container.querySelectorAll('code')).map(code => code.textContent);
    expect(codes).toEqual(['`', 'a`b', '  spaced  ']);
  });

  it('keeps default chat rendering byte-identical', () => {
    const source = '![local](data:image/png;base64,AA)\n\n[relative](../next)\n\n[external](https://example.com)';
    expect(renderMarkdown(source)).toBe(
      '<p><img src="data:image/png;base64,AA" alt="local" loading="lazy" decoding="async"></p>\n' +
      '<p><a href="../next">relative</a></p>\n' +
      '<p><a href="https://example.com" rel="noopener noreferrer">external</a></p>\n'
    );
  });
});
