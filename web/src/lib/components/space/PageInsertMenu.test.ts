import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import type { LibraryAsset } from '../../api';
import { parseChartSpec } from '../../chart-spec';
import type { PageSummary } from '../../space-api';
import type { PageTreeNode } from '../../space-state.svelte';
import PageInsertMenu from './PageInsertMenu.svelte';
import {
  CHART_INSERT_TEMPLATE,
  CHART_SPEC_TEMPLATE,
  PAGE_INSERT_ITEMS,
  insertAtCaret,
  insertAtLineStart,
  insertBlockOverSelection,
  insertReplacingSelection,
  isBlockInsertItem,
  pageAssetReference,
  pageImageMarkdown,
  pageInsertMarkdown,
  pageLinkMarkdown,
  type PageAssetReference,
  type PageInsertChoice
} from './page-insert-content';

const testTextareas: HTMLTextAreaElement[] = [];

afterEach(() => {
  cleanup();
  for (const textarea of testTextareas) textarea.remove();
  testTextareas.length = 0;
});

function makeAsset(overrides: Partial<LibraryAsset> = {}): LibraryAsset {
  return {
    id: 'lib-image-1',
    attachment_id: 'attachment-1',
    origin: 'uploaded',
    kind: 'image',
    title: 'Diagram',
    source_conversation_id: null,
    source_conversation_title: null,
    source_message_id: null,
    source_run_id: null,
    favorite: false,
    saved_at_ms: 1,
    deleted_at_ms: null,
    name: 'diagram.png',
    media_type: 'image/png',
    bytes: 100,
    sha256: 'a'.repeat(64),
    ...overrides
  };
}

function makePage(overrides: Partial<PageSummary> = {}): PageSummary {
  return {
    id: 'page-42',
    parent_id: null,
    title: 'Guide',
    revision: 1,
    created_at_ms: 1,
    updated_at_ms: 2,
    archived_at_ms: null,
    auto_apply: false,
    last_refresh_at_ms: null,
    ...overrides
  };
}

function makeTextarea(value = 'existing text') {
  const textarea = document.createElement('textarea');
  textarea.value = value;
  textarea.setSelectionRange(3, 3);
  document.body.appendChild(textarea);
  testTextareas.push(textarea);
  return textarea;
}

function renderMenu(overrides: Record<string, unknown> = {}) {
  const textarea = makeTextarea();
  const props = {
    open: true,
    anchor: { left: 20, bottom: 40 } as DOMRect,
    assets: [] as LibraryAsset[],
    pageTree: [] as PageTreeNode[],
    textarea,
    onOpenChange: vi.fn(),
    onChoose: vi.fn(),
    onCreateImageReference: vi.fn().mockResolvedValue(true),
    ...overrides
  };
  return { ...render(PageInsertMenu, { props }), props, textarea };
}

describe('page insert content', () => {
  it('defines all insert items and their exact Markdown', () => {
    expect(PAGE_INSERT_ITEMS.map(item => item.label)).toEqual([
      'Heading 2', 'Heading 3', 'Checklist', 'Table', 'Code block', 'Chart', 'Prompt', 'Image from Library', 'Link to page'
    ]);
    expect(pageInsertMarkdown('heading-2')).toBe('## Untitled heading\n');
    expect(pageInsertMarkdown('heading-3')).toBe('### Untitled subheading\n');
    expect(pageInsertMarkdown('checklist')).toBe('- [ ] Task 1\n- [ ] Task 2\n- [ ] Task 3\n');
    expect(pageInsertMarkdown('table')).toBe('| Column 1 | Column 2 |\n| --- | --- |\n|  |  |\n');
    const fence = String.fromCharCode(96).repeat(3);
    expect(pageInsertMarkdown('code-block')).toBe(fence + 'text\nYour code here\n' + fence + '\n');
    expect(pageInsertMarkdown('chart')).toBe(CHART_INSERT_TEMPLATE);
    expect(CHART_INSERT_TEMPLATE).toContain('Chart fields to edit: type, title, subtitle, data.values, x.key, series[].key, series[].name');
    expect(CHART_INSERT_TEMPLATE).not.toContain('<!--');
    expect(pageInsertMarkdown('prompt')).toBe(fence + 'prompt\nWrite your prompt here.\n' + fence + '\n');
    expect(pageInsertMarkdown('image-from-library')).toBeNull();
    expect(pageInsertMarkdown('link-to-page')).toBeNull();

    const asset = makeAsset();
    expect(pageAssetReference(asset)).toEqual({ attachment_id: 'attachment-1', name: 'diagram.png', media_type: 'image/png' });
    expect(pageImageMarkdown(asset)).toBe('![diagram.png](/api/v1/attachments/attachment-1)\n');
    expect(pageLinkMarkdown('Guide', 'page-42')).toBe('[Guide](#/space/pages/page-42)\n');
  });

  it('inserts the exact chart payload from the fence and parses without warnings', () => {
    const markdown = pageInsertMarkdown('chart');
    expect(markdown).toBe(CHART_INSERT_TEMPLATE);
    const fence = String.fromCharCode(96).repeat(3);
    const start = markdown!.indexOf(fence + 'chart\n') + fence.length + 'chart\n'.length;
    const end = markdown!.indexOf('\n' + fence, start);
    const exactInsertedPayload = markdown!.slice(start, end);
    const result = parseChartSpec(exactInsertedPayload);
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.warnings).toEqual([]);
      expect(result.spec.title).toBe('Revenue by month');
      expect(result.spec.subtitle).toContain('Chart fields to edit');
    }
    const parsedPayload = JSON.parse(exactInsertedPayload);
    expect(parsedPayload.version).toBe(1);
    expect(parsedPayload.series).toEqual([{ key: 'revenue', name: 'Revenue' }]);
    expect(CHART_SPEC_TEMPLATE).toContain('"version": 1');
    expect(CHART_SPEC_TEMPLATE).not.toContain('subtitle');
  });

  it('inserts at a caret, at a line start, and over a selection with the caret at the end', () => {
    expect(insertAtCaret('before after', 'multi\nline', 7)).toEqual({
      value: 'before multi\nlineafter', caret: 17, selectionStart: 17, selectionEnd: 17
    });
    expect(insertAtLineStart('First\nSecond text', '## Heading\n', 12)).toEqual({
      value: 'First\n## Heading\nSecond text', caret: 17, selectionStart: 17, selectionEnd: 17
    });
    expect(insertReplacingSelection('0123456789', 'multi\nline', 7, 2)).toEqual({
      value: '01multi\nline789', caret: 12, selectionStart: 12, selectionEnd: 12
    });
  });

  it('gives a block insert a line of its own so it never lands inside a line', () => {
    expect(isBlockInsertItem('heading-2')).toBe(true);
    expect(isBlockInsertItem('chart')).toBe(true);
    expect(isBlockInsertItem('image-from-library')).toBe(false);
    // A caret at the end of a fence close: the block starts on the next line.
    expect(insertBlockOverSelection('```', '## Untitled heading\n', 3, 3)).toEqual({
      value: '```\n## Untitled heading\n', caret: 24, selectionStart: 24, selectionEnd: 24
    });
    // A caret that already sits at a line start keeps the exact Markdown.
    expect(insertBlockOverSelection('Text\n', '## Untitled heading\n', 5, 5)).toEqual({
      value: 'Text\n## Untitled heading\n', caret: 25, selectionStart: 25, selectionEnd: 25
    });
    // A caret in the middle of a line breaks that line first.
    expect(insertBlockOverSelection('a\nb\n', '## Untitled heading\n', 2, 2)).toEqual({
      value: 'a\n## Untitled heading\nb\n', caret: 22, selectionStart: 22, selectionEnd: 22
    });
    // A selection is replaced, and the break follows the selection.
    expect(insertBlockOverSelection('Text\n', '## Untitled heading\n', 0, 4)).toEqual({
      value: '## Untitled heading\n\n', caret: 20, selectionStart: 20, selectionEnd: 20
    });
  });
});

describe('PageInsertMenu', () => {
  it('opens as a portal, closes on Escape, and restores the textarea caret', async () => {
    const { props, textarea } = renderMenu();
    const menu = await screen.findByRole('menu', { name: 'Insert page content' });
    expect(menu.parentElement).toBe(document.body);
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole('menuitem', { name: 'Heading 2' })));

    await fireEvent.keyDown(menu, { key: 'Escape' });
    expect(props.onOpenChange).toHaveBeenCalledWith(false);
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull());
    await waitFor(() => expect(document.activeElement).toBe(textarea));
    expect(textarea.selectionStart).toBe(3);
    expect(textarea.selectionEnd).toBe(3);
  });

  it('opens again after a choice closed it', async () => {
    const onChoose = vi.fn((choice: PageInsertChoice) => undefined);
    const { props, rerender } = renderMenu({ onChoose });
    await screen.findByRole('menu', { name: 'Insert page content' });

    await fireEvent.click(screen.getByRole('menuitem', { name: 'Heading 2' }));
    expect(onChoose).toHaveBeenCalledOnce();
    expect(props.onOpenChange).toHaveBeenCalledWith(false);

    await rerender({ ...props, open: false });
    await rerender({ ...props, open: true });
    expect(screen.getByRole('menu', { name: 'Insert page content' })).toBeTruthy();
    expect(screen.getByRole('menuitem', { name: 'Chart' })).toBeTruthy();
  });

  it('navigates with arrow keys and chooses the focused item with Enter', async () => {
    const onChoose = vi.fn((choice: PageInsertChoice) => undefined);
    renderMenu({ onChoose });
    const menu = await screen.findByRole('menu');
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole('menuitem', { name: 'Heading 2' })));
    await fireEvent.keyDown(menu, { key: 'ArrowDown' });
    expect(document.activeElement).toBe(screen.getByRole('menuitem', { name: 'Heading 3' }));
    await fireEvent.keyDown(document.activeElement!, { key: 'Enter' });
    expect(onChoose).toHaveBeenCalledWith(expect.objectContaining({
      id: 'heading-3', markdown: '### Untitled subheading\n', selection: { start: 3, end: 3 }
    }));
  });

  it('chooses a page-tree title and inserts a route-only link', async () => {
    const page = makePage();
    const onChoose = vi.fn((choice: PageInsertChoice) => undefined);
    renderMenu({ pageTree: [{ page, children: [] }], onChoose });
    await fireEvent.click(await screen.findByRole('menuitem', { name: 'Link to page' }));
    await fireEvent.click(await screen.findByRole('menuitem', { name: 'Guide' }));
    expect(onChoose).toHaveBeenCalledWith(expect.objectContaining({
      id: 'link-to-page', page, markdown: '[Guide](#/space/pages/page-42)\n'
    }));
    const choice = onChoose.mock.calls[0][0];
    const destination = choice.markdown.match(/\]\(([^)]+)\)/)?.[1] ?? '';
    expect(destination).toBe('#/space/pages/page-42');
    expect(destination).not.toMatch(/^https?:\/\//i);
  });

  it('creates the page reference before handing off the image line', async () => {
    const operations: string[] = [];
    const references: PageAssetReference[] = [];
    let body = 'existing text';
    const asset = makeAsset();
    const onCreateImageReference = vi.fn(async (reference: PageAssetReference) => {
      operations.push('reference');
      references.push(reference);
      return true;
    });
    const onChoose = vi.fn((choice: PageInsertChoice) => {
      operations.push('markdown');
      const edit = insertReplacingSelection(body, choice.markdown, choice.selection.start, choice.selection.end);
      body = edit.value;
      return edit.caret;
    });
    renderMenu({ assets: [asset], onCreateImageReference, onChoose });
    await fireEvent.click(await screen.findByRole('menuitem', { name: 'Image from Library' }));
    await fireEvent.click(await screen.findByRole('menuitem', { name: 'diagram.png' }));

    expect(operations).toEqual(['reference', 'markdown']);
    expect(references).toEqual([{ attachment_id: 'attachment-1', name: 'diagram.png', media_type: 'image/png' }]);
    expect(body).toBe('exi![diagram.png](/api/v1/attachments/attachment-1)\nsting text');
  });

  it('inserts nothing when creating the page reference fails', async () => {
    const onChoose = vi.fn();
    const onCreateImageReference = vi.fn().mockResolvedValue(false);
    renderMenu({ assets: [makeAsset()], onCreateImageReference, onChoose });
    await fireEvent.click(await screen.findByRole('menuitem', { name: 'Image from Library' }));
    await fireEvent.click(await screen.findByRole('menuitem', { name: 'diagram.png' }));
    expect((await screen.findByRole('alert')).textContent).toContain('No image Markdown was inserted.');
    expect(onChoose).not.toHaveBeenCalled();
  });
});
