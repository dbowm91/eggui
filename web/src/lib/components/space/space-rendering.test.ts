import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render } from '@testing-library/svelte';
import { renderMarkdown } from '../../markdown';
import type { PageTreeNode } from '../../space-state.svelte';
import PageTree from './PageTree.svelte';

afterEach(cleanup);

describe('Space text and Markdown security', () => {
  it('renders a path-like page title as plain text, not a path or markup', () => {
    const title = '../../etc/passwd <img src=x onerror=alert(1)>';
    const page = {
      id: 'p1', parent_id: null, title, body_md: '', revision: 1,
      created_at_ms: 1, updated_at_ms: 1, archived_at_ms: null, auto_apply: false, last_refresh_at_ms: null
    };
    const roots: PageTreeNode[] = [{ page, children: [] }];
    const { container } = render(PageTree, { props: { roots, selectedId: 'p1', onSelect: vi.fn() } });

    const item = container.querySelector('[role="treeitem"]');
    expect(item?.textContent).toContain(title);
    expect(container.querySelector('img, a, script')).toBeNull();
  });

  it('rejects raw HTML and javascript links through the chat Markdown sanitizer', () => {
    const html = renderMarkdown('<script>alert(1)</script>\n\n[run](javascript:alert(1))');

    expect(html).not.toContain('<script');
    expect(html).not.toMatch(/href=["']javascript:/i);
  });
});
