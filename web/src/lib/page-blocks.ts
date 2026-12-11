export type PageBlockKind =
  | 'heading'
  | 'paragraph'
  | 'bulleted'
  | 'numbered'
  | 'checklist'
  | 'quote'
  | 'code'
  | 'table'
  | 'divider'
  | 'chart'
  | 'prompt'
  | 'widget';

export type PageBlock = {
  /** The position of the block in the body, 0-based, in document order. */
  index: number;
  kind: PageBlockKind;
  /** The heading level, 1 to 6. Null for every other kind. */
  level: number | null;
  /** Inline Markdown without the block marker; empty for fenced blocks and tables. */
  inline: string;
  /** Plain text with inline emphasis, code and link markers removed. */
  text: string;
  /** Checklist state, or null for every other kind. */
  checked: boolean | null;
  /** Exact source bytes without the whitespace around the block. */
  source: string;
  /** Whitespace assigned before the block. */
  before: string;
  /** Whitespace assigned after the block, up to the next block. */
  after: string;
  /** Offset of the first character of source in the body. */
  startOffset: number;
  /** Offset just past the last character of source in the body. */
  endOffset: number;
  /** Zero-based line of the first source line. */
  line: number;
  /** Zero-based line of the last source line. */
  endLine: number;
  /** Original list marker or opening fence. */
  marker: string | null;
};

type SourceLine = { start: number; contentEnd: number; number: number; content: string };
type HeadingLine = { level: number; inline: string };
type ListLine = { marker: string; inline: string };
type ChecklistLine = { marker: string; inline: string; checked: boolean };
type Fence = { character: string; length: number; info: string; marker: string };
type RawBlock = Omit<PageBlock, 'index' | 'before' | 'after'>;

function sourceLines(body: string): SourceLine[] {
  const lines: SourceLine[] = [];
  let start = 0;
  let number = 0;
  while (start < body.length) {
    const newline = body.indexOf('\n', start);
    const rawEnd = newline < 0 ? body.length : newline;
    const contentEnd = newline >= 0 && body[rawEnd - 1] === '\r' ? rawEnd - 1 : rawEnd;
    lines.push({ start, contentEnd, number, content: body.slice(start, contentEnd) });
    start = newline < 0 ? body.length : newline + 1;
    number += 1;
  }
  return lines;
}

function headingLine(line: string): HeadingLine | null {
  const match = /^(#{1,6})[ \t](.*)$/.exec(line);
  if (!match) return null;
  let inline = match[2].trim();
  const closing = /[ \t]+#+[ \t]*$/.exec(inline);
  if (closing) inline = inline.slice(0, closing.index).trimEnd();
  return { level: match[1].length, inline };
}

function checklistLine(line: string): ChecklistLine | null {
  const match = /^([-*])([ \t]+)\[([ xX])\][ \t]*(.*)$/.exec(line);
  if (!match) return null;
  return { marker: match[1] + match[2][0], inline: match[4].trim(), checked: match[3].toLowerCase() === 'x' };
}

function bulletedLine(line: string): ListLine | null {
  const match = /^([-*])([ \t])(.*)$/.exec(line);
  if (!match || checklistLine(line)) return null;
  return { marker: match[1] + match[2], inline: match[3].trim() };
}

function numberedLine(line: string): ListLine | null {
  const match = /^(\d{1,9}[.)])([ \t])(.*)$/.exec(line);
  if (!match) return null;
  return { marker: match[1] + match[2], inline: match[3].trim() };
}

function quoteLine(line: string): string | null {
  return /^>[ \t]/.test(line) ? line.slice(2).trim() : null;
}

function fenceLine(line: string): Fence | null {
  let indent = 0;
  while (line[indent] === ' ') indent += 1;
  if (indent > 3) return null;
  const rest = line.slice(indent);
  const character = rest[0];
  if (character !== '\x60' && character !== '~') return null;
  let length = 0;
  while (rest[length] === character) length += 1;
  if (length < 3) return null;
  return { character, length, info: rest.slice(length).trim(), marker: line };
}

function isFenceClose(line: string, fence: Fence): boolean {
  let indent = 0;
  while (line[indent] === ' ') indent += 1;
  if (indent > 3) return false;
  const rest = line.slice(indent);
  if (rest[0] !== fence.character) return false;
  let length = 0;
  while (rest[length] === fence.character) length += 1;
  return length >= fence.length && rest.slice(length).trim() === '';
}

function isDivider(line: string): boolean {
  return /^[ \t]*(?:-{3,}|\*{3,}|_{3,})[ \t]*$/.test(line);
}

function isSpecialStart(line: string): boolean {
  return headingLine(line) !== null || fenceLine(line) !== null || checklistLine(line) !== null ||
    bulletedLine(line) !== null || numberedLine(line) !== null || quoteLine(line) !== null ||
    line.startsWith('|') || isDivider(line);
}

function makeRawBlock(
  body: string,
  lines: SourceLine[],
  startIndex: number,
  endIndex: number,
  kind: PageBlockKind,
  inline: string,
  options: { level?: number; checked?: boolean; marker?: string | null } = {}
): RawBlock {
  const startOffset = lines[startIndex].start;
  const endOffset = lines[endIndex].contentEnd;
  return {
    kind,
    level: options.level ?? null,
    inline,
    text: pageBlockPlainText(inline),
    checked: options.checked ?? null,
    source: body.slice(startOffset, endOffset),
    startOffset,
    endOffset,
    line: lines[startIndex].number,
    endLine: lines[endIndex].number,
    marker: options.marker ?? null
  };
}

/** Parse a page body into lossless blocks while preserving each source slice. */
export function parsePageBlocks(body: string): PageBlock[] {
  const lines = sourceLines(body);
  const rawBlocks: RawBlock[] = [];
  let index = 0;

  while (index < lines.length) {
    if (/^[ \t]*$/.test(lines[index].content)) {
      index += 1;
      continue;
    }

    const startIndex = index;
    const content = lines[index].content;
    const heading = headingLine(content);
    const fence = fenceLine(content);
    const checklist = checklistLine(content);
    const bullet = bulletedLine(content);
    const numbered = numberedLine(content);
    const quote = quoteLine(content);
    let endIndex = index;
    let kind: PageBlockKind;
    let inline = '';
    let options: { level?: number; checked?: boolean; marker?: string | null } = {};

    if (fence) {
      kind = fence.info === 'chart' ? 'chart' : fence.info === 'prompt' ? 'prompt' : fence.info === 'ui' ? 'widget' : 'code';
      while (endIndex + 1 < lines.length) {
        endIndex += 1;
        if (isFenceClose(lines[endIndex].content, fence)) break;
      }
      options = { marker: fence.marker };
    } else if (heading) {
      kind = 'heading';
      inline = heading.inline;
      options = { level: heading.level };
    } else if (checklist) {
      kind = 'checklist';
      inline = checklist.inline;
      options = { checked: checklist.checked, marker: checklist.marker };
    } else if (bullet) {
      kind = 'bulleted';
      inline = bullet.inline;
      options = { marker: bullet.marker };
    } else if (numbered) {
      kind = 'numbered';
      inline = numbered.inline;
      options = { marker: numbered.marker };
    } else if (quote) {
      kind = 'quote';
      const quoteLines = [quote];
      while (endIndex + 1 < lines.length) {
        const nextQuote = quoteLine(lines[endIndex + 1].content);
        if (nextQuote === null) break;
        endIndex += 1;
        quoteLines.push(nextQuote);
      }
      inline = quoteLines.join('\n');
    } else if (content.startsWith('|')) {
      kind = 'table';
      while (endIndex + 1 < lines.length && lines[endIndex + 1].content.startsWith('|')) endIndex += 1;
    } else if (isDivider(content)) {
      kind = 'divider';
    } else {
      kind = 'paragraph';
      const paragraphLines = [content];
      while (endIndex + 1 < lines.length) {
        const next = lines[endIndex + 1].content;
        if (/^[ \t]*$/.test(next) || isSpecialStart(next)) break;
        endIndex += 1;
        paragraphLines.push(next);
      }
      inline = paragraphLines.join('\n');
    }

    rawBlocks.push(makeRawBlock(body, lines, startIndex, endIndex, kind, inline, options));
    index = endIndex + 1;
  }

  if (rawBlocks.length === 0) {
    if (body.length === 0) return [];
    const line = body.split('\n').length - 1;
    return [{
      index: 0, kind: 'paragraph', level: null, inline: '', text: '', checked: null, source: '',
      before: body, after: '', startOffset: body.length, endOffset: body.length, line, endLine: line, marker: null
    }];
  }

  const blocks: PageBlock[] = rawBlocks.map((block, blockIndex) => ({ ...block, index: blockIndex, before: '', after: '' }));
  blocks[0].before = body.slice(0, blocks[0].startOffset);
  // Assign each inter-block line break once so the round-trip join cannot duplicate it.
  for (let blockIndex = 0; blockIndex < blocks.length - 1; blockIndex += 1) {
    const block = blocks[blockIndex];
    const next = blocks[blockIndex + 1];
    const newline = body.indexOf('\n', block.endOffset);
    const separatorEnd = newline >= 0 && newline < next.startOffset ? newline + 1 : next.startOffset;
    block.after = body.slice(block.endOffset, separatorEnd);
    next.before = body.slice(separatorEnd, next.startOffset);
  }
  const last = blocks[blocks.length - 1];
  last.after = body.slice(last.endOffset);
  return blocks;
}

/** Return a block source; fenced kinds use marker as the complete fence line. */
export function pageBlockSource(
  kind: PageBlockKind,
  inline: string,
  options?: { level?: number; checked?: boolean; marker?: string | null }
): string {
  const settings = options ?? {};
  switch (kind) {
    case 'heading': return '#'.repeat(settings.level ?? 1) + ' ' + inline;
    case 'paragraph': return inline;
    case 'bulleted': return (settings.marker ?? '- ') + inline;
    case 'numbered': return (settings.marker ?? '1. ') + inline;
    case 'checklist': return (settings.marker ?? '- ') + '[' + (settings.checked ? 'x' : ' ') + '] ' + inline;
    case 'quote': return inline.split('\n').map(line => '> ' + line).join('\n');
    case 'divider': return '---';
    case 'code':
    case 'chart':
    case 'prompt':
    case 'widget': {
      const fence = settings.marker ?? '\x60\x60\x60';
      return fence + '\n' + inline + '\n' + fence;
    }
  }
  return '';
}

/** Replace only the block source, leaving all surrounding bytes untouched. */
export function replacePageBlock(body: string, block: PageBlock, source: string): string {
  return body.slice(0, block.startOffset) + source + body.slice(block.endOffset);
}

/** Remove a block and collapse the whitespace around it to one separator when needed. */
export function removePageBlock(body: string, block: PageBlock): string {
  const left = body.slice(0, block.startOffset).replace(/[ \t\r\n]+$/, '');
  const right = body.slice(block.endOffset).replace(/^[ \t\r\n]+/, '');
  if (!left && !right) return '';
  if (!left) return right;
  if (!right) return left;
  return left + lineEndingFor(body, block) + right;
}

/** Insert a block on its own line, keeping the original following whitespace after it. */
export function insertPageBlockAfter(body: string, block: PageBlock, source: string): string {
  return body.slice(0, block.endOffset) + lineEndingFor(body, block) + source + body.slice(block.endOffset);
}

function lineEndingFor(body: string, block: PageBlock): string {
  const source = body.slice(block.startOffset, block.endOffset);
  if (source.includes('\r\n')) return '\r\n';
  if (body.slice(block.endOffset, block.endOffset + 2) === '\r\n') return '\r\n';
  if (body.slice(block.startOffset - 2, block.startOffset) === '\r\n') return '\r\n';
  return '\n';
}

/** Remove common inline Markdown markers so labels stay readable. */
export function pageBlockPlainText(inline: string): string {
  return inline
    .replace(/!\[([^\]]*)\]\([^)]*\)/g, '$1')
    .replace(/\[([^\]]+)\]\([^)]*\)/g, '$1')
    .replace(/(\*\*|__)(.+?)\1/g, '$2')
    .replace(/~~(.+?)~~/g, '$1')
    .replace(/\x60+([^\x60]+?)\x60+/g, '$1')
    .replace(/(^|[^*])\*([^*\n]+)\*(?!\*)/g, '$1$2')
    .replace(/(^|[^\w])_([^_\n]+)_(?!\w)/g, '$1$2');
}
