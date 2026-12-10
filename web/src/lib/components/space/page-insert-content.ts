import type { LibraryAsset } from '../../api';
import type { PageSummary } from '../../space-api';

export type PageInsertItemId =
  | 'heading-2'
  | 'heading-3'
  | 'checklist'
  | 'table'
  | 'code-block'
  | 'chart'
  | 'prompt'
  | 'image-from-library'
  | 'link-to-page';

export type PageInsertItem = {
  id: PageInsertItemId;
  label: string;
  kind: 'text' | 'image-picker' | 'page-picker';
};

export const PAGE_INSERT_ITEMS: readonly PageInsertItem[] = [
  { id: 'heading-2', label: 'Heading 2', kind: 'text' },
  { id: 'heading-3', label: 'Heading 3', kind: 'text' },
  { id: 'checklist', label: 'Checklist', kind: 'text' },
  { id: 'table', label: 'Table', kind: 'text' },
  { id: 'code-block', label: 'Code block', kind: 'text' },
  { id: 'chart', label: 'Chart', kind: 'text' },
  { id: 'prompt', label: 'Prompt', kind: 'text' },
  { id: 'image-from-library', label: 'Image from Library', kind: 'image-picker' },
  { id: 'link-to-page', label: 'Link to page', kind: 'page-picker' }
];

const FENCE = String.fromCharCode(96).repeat(3);

/** The version-1 example the chart specification documents. */
const CHART_EXAMPLE = {
  version: 1,
  type: 'bar',
  title: 'Revenue by month',
  data: {
    values: [
      { month: 'Jan', revenue: 12 },
      { month: 'Feb', revenue: 18 }
    ]
  },
  x: { key: 'month' },
  series: [{ key: 'revenue', name: 'Revenue' }]
};

/** The documented version-1 chart spec. */
export const CHART_SPEC_TEMPLATE = JSON.stringify(CHART_EXAMPLE, null, 2);

/**
 * The chart a new page starts with.
 *
 * The field note rides in the chart's own subtitle: the preview shows it on
 * the chart, the page keeps no stray comment line, and the spec still parses
 * without a warning.
 */
export const CHART_INSERT_TEMPLATE =
  FENCE + 'chart\n' + JSON.stringify({
    version: CHART_EXAMPLE.version,
    type: CHART_EXAMPLE.type,
    title: CHART_EXAMPLE.title,
    subtitle: 'Chart fields to edit: type, title, subtitle, data.values, x.key, series[].key, series[].name.',
    data: CHART_EXAMPLE.data,
    x: CHART_EXAMPLE.x,
    series: CHART_EXAMPLE.series
  }, null, 2) + '\n' + FENCE + '\n';

const TEXT_INSERTS: Partial<Record<PageInsertItemId, string>> = {
  'heading-2': '## Untitled heading\n',
  'heading-3': '### Untitled subheading\n',
  checklist: '- [ ] Task 1\n- [ ] Task 2\n- [ ] Task 3\n',
  table: '| Column 1 | Column 2 |\n| --- | --- |\n|  |  |\n',
  'code-block': FENCE + 'text\nYour code here\n' + FENCE + '\n',
  chart: CHART_INSERT_TEMPLATE,
  prompt: FENCE + 'prompt\nWrite your prompt here.\n' + FENCE + '\n'
};

export function pageInsertMarkdown(itemId: PageInsertItemId): string | null {
  return TEXT_INSERTS[itemId] ?? null;
}

export type PageAssetReference = Pick<LibraryAsset, 'attachment_id' | 'name' | 'media_type'>;

export function pageAssetReference(asset: PageAssetReference): PageAssetReference {
  return {
    attachment_id: asset.attachment_id,
    name: asset.name,
    media_type: asset.media_type
  };
}

function escapeMarkdownLabel(value: string): string {
  const slash = String.fromCharCode(92);
  return value
    .split(slash).join(slash + slash)
    .split('[').join(slash + '[')
    .split(']').join(slash + ']')
    .split(String.fromCharCode(13)).join(' ')
    .split(String.fromCharCode(10)).join(' ');
}

export function pageImageMarkdown(asset: Pick<LibraryAsset, 'attachment_id' | 'name'>): string {
  return '![' + escapeMarkdownLabel(asset.name) + '](/api/v1/attachments/' + encodeURIComponent(asset.attachment_id) + ')\n';
}

export function pageLinkMarkdown(title: string, id: string): string {
  return '[' + escapeMarkdownLabel(title) + '](#/space/pages/' + encodeURIComponent(id) + ')\n';
}

export type PageTextSelection = { start: number; end: number };

export type PageInsertChoice =
  | { id: Exclude<PageInsertItemId, 'image-from-library' | 'link-to-page'>; markdown: string; selection: PageTextSelection }
  | { id: 'image-from-library'; markdown: string; selection: PageTextSelection; asset: LibraryAsset; reference: PageAssetReference }
  | { id: 'link-to-page'; markdown: string; selection: PageTextSelection; page: PageSummary };
export type PageTextEdit = {
  value: string;
  caret: number;
  selectionStart: number;
  selectionEnd: number;
};

function offset(value: string, candidate: number): number {
  return Math.min(value.length, Math.max(0, Number.isFinite(candidate) ? Math.trunc(candidate) : 0));
}

export function insertReplacingSelection(
  value: string,
  insertedText: string,
  selectionStart: number,
  selectionEnd: number
): PageTextEdit {
  const first = offset(value, selectionStart);
  const last = offset(value, selectionEnd);
  const start = Math.min(first, last);
  const end = Math.max(first, last);
  const caret = start + insertedText.length;
  return {
    value: value.slice(0, start) + insertedText + value.slice(end),
    caret,
    selectionStart: caret,
    selectionEnd: caret
  };
}

export function insertAtCaret(value: string, insertedText: string, caret: number): PageTextEdit {
  const position = offset(value, caret);
  return insertReplacingSelection(value, insertedText, position, position);
}

export function insertAtLineStart(value: string, insertedText: string, caret: number): PageTextEdit {
  const position = offset(value, caret);
  const lineStart = value.lastIndexOf('\n', position - 1) + 1;
  return insertAtCaret(value, insertedText, lineStart);
}

/**
 * The items that need a line of their own.
 *
 * A heading, a table or a fence is a block: it cannot share a line with
 * other text without changing what the page means.
 */
const BLOCK_INSERT_ITEMS: ReadonlySet<PageInsertItemId> = new Set<PageInsertItemId>([
  'heading-2',
  'heading-3',
  'checklist',
  'table',
  'code-block',
  'chart',
  'prompt'
]);

/** Whether an insert item is a block that needs a line of its own. */
export function isBlockInsertItem(itemId: PageInsertItemId): boolean {
  return BLOCK_INSERT_ITEMS.has(itemId);
}

/**
 * Insert a block over the current selection.
 *
 * The block starts on a line of its own: when the selection begins in the
 * middle of a line the insert breaks that line first, so a heading never
 * lands inside a paragraph or a fence close.
 */
export function insertBlockOverSelection(
  value: string,
  insertedText: string,
  selectionStart: number,
  selectionEnd: number
): PageTextEdit {
  const first = offset(value, selectionStart);
  const last = offset(value, selectionEnd);
  const start = Math.min(first, last);
  const end = Math.max(first, last);
  const text = start > 0 && value[start - 1] !== '\n' ? '\n' + insertedText : insertedText;
  return insertReplacingSelection(value, text, start, end);
}
