/**
 * Space M008: the page checklist grammar.
 *
 * This mirrors the store's `page_task_items` exactly, so the client and the
 * server agree on what a task item is and on the text that guards a toggle: a
 * line starts (after optional spaces or tabs) with `-` or `*`, then at least
 * one space or tab, then the marker `[ ]`, `[x]` or `[X]`. The item text is the
 * rest of that line, trimmed. A line inside a fenced code block is never a
 * task item.
 */

export type PageTaskItem = {
  /** Zero-based line index in the page body. */
  line: number;
  /** The item text: the rest of the line after the marker, trimmed. */
  text: string;
  checked: boolean;
  /** Offset of the marker inside the line. */
  markerStart: number;
};

export type ParsedPageTaskItem = {
  markerStart: number;
  text: string;
  checked: boolean;
};

function isSpaceOrTab(character: string | undefined): boolean {
  return character === ' ' || character === '\t';
};

/** One line of the checklist grammar, or null when the line is not an item. */
export function parsePageTaskItemLine(line: string): ParsedPageTaskItem | null {
  let cursor = 0;
  while (isSpaceOrTab(line[cursor])) cursor += 1;
  const bullet = line[cursor];
  if (bullet !== '-' && bullet !== '*') return null;
  cursor += 1;
  const separatorStart = cursor;
  while (isSpaceOrTab(line[cursor])) cursor += 1;
  if (cursor === separatorStart) return null;
  const marker = line.slice(cursor, cursor + 3);
  let checked: boolean;
  if (marker === '[ ]') checked = false;
  else if (marker === '[x]' || marker === '[X]') checked = true;
  else return null;
  return { markerStart: cursor, text: line.slice(cursor + 3).trim(), checked };
};

function codeFenceOpen(line: string): { marker: string; length: number } | null {
  const indent = line.length - line.replace(/^ +/, '').length;
  if (indent > 3) return null;
  const rest = line.slice(indent);
  const marker = rest[0];
  if (marker !== '`' && marker !== '~') return null;
  let length = 0;
  while (rest[length] === marker) length += 1;
  if (length < 3) return null;
  const info = rest.slice(length).trim();
  if (marker === '`' && info.includes('`')) return null;
  return { marker, length };
};

function codeFenceClose(line: string, marker: string, openingLength: number): boolean {
  const indent = line.length - line.replace(/^ +/, '').length;
  if (indent > 3) return false;
  const rest = line.slice(indent);
  let length = 0;
  while (rest[length] === marker) length += 1;
  return length >= openingLength && rest.slice(length).trim() === '';
};

/** The body split into lines the way the store splits it. */
export function pageBodyLines(bodyMd: string): string[] {
  return bodyMd.split('\n').map(line => (line.endsWith('\r') ? line.slice(0, -1) : line));
};

/** Every task item in a page body, in line order. */
export function pageTaskItems(bodyMd: string): PageTaskItem[] {
  const items: PageTaskItem[] = [];
  const lines = pageBodyLines(bodyMd);
  let fence: { marker: string; length: number } | null = null;
  for (let index = 0; index < lines.length; index += 1) {
    const line = lines[index];
    if (fence) {
      if (codeFenceClose(line, fence.marker, fence.length)) fence = null;
      continue;
    }
    const open = codeFenceOpen(line);
    if (open) {
      fence = open;
      continue;
    }
    const parsed = parsePageTaskItemLine(line);
    if (!parsed) continue;
    items.push({ line: index, text: parsed.text, checked: parsed.checked, markerStart: parsed.markerStart });
  }
  return items;
};

/** The guard text for one line, or null when the line is not a task item. */
export function pageTaskItemText(bodyMd: string, line: number): string | null {
  const lines = pageBodyLines(bodyMd);
  if (line < 0 || line >= lines.length) return null;
  const parsed = parsePageTaskItemLine(lines[line]);
  return parsed ? parsed.text : null;
};
