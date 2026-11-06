import { describe, expect, it } from 'vitest';
import { renderMarkdown } from './markdown';

describe('markdown rendering', () => {
  it('renders headings, code copy controls, and MathML', () => {
    const html = renderMarkdown('# Heading\n\n```js\nalert(1)\n```\n\n$E=mc^2$');
    expect(html).toContain('<h1>Heading</h1>');
    expect(html).toContain('data-copy-code');
    expect(html).toContain('<math');
  });

  it('removes executable HTML and javascript links', () => {
    const html = renderMarkdown('<script>alert(1)</script>\n\n<img src=x onerror=alert(1)>\n\n[bad](javascript:alert(1))');
    expect(html).not.toContain('<script');
    expect(html).not.toContain('<img');
    expect(html).not.toContain('href="javascript:');
  });
});
