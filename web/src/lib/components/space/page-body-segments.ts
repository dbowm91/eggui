/**
 * Space M006: split a page section body into Markdown, chart, ui and prompt segments.
 *
 * Every segment carries the line it starts on. A checklist item that sits after a
 * chart or a prompt fence still addresses its own line in the whole page body, so
 * the line numbers the editor sends to the server stay right.
 */

export type TextPageBodySegment = {
  kind: 'text';
  markdown: string;
  /** The line of the section body where this segment's text starts. */
  startLine: number;
};

export type ChartPageBodySegment = {
  kind: 'chart';
  raw: string;
  index: number;
  /** False while the fence is still open during streaming. */
  closed: boolean;
  startLine: number;
};

export type UiPageBodySegment = {
  kind: 'ui';
  raw: string;
  index: number;
  /** False while the fence is still open during streaming. */
  closed: boolean;
  startLine: number;
};

export type PromptPageBodySegment = {
  kind: 'prompt';
  text: string;
  index: number;
  closed: boolean;
  startLine: number;
};

export type PageBodySegment = TextPageBodySegment | ChartPageBodySegment | UiPageBodySegment | PromptPageBodySegment;

type OpenFence = {
  kind: 'text' | 'chart' | 'ui' | 'prompt';
  marker: string;
  length: number;
  content: string[];
  startLine: number;
};

const openingFence = /^( {0,3})(\x60{3,}|~{3,})(.*)$/;
const closingFence = /^ {0,3}(\x60{3,}|~{3,})[\t ]*$/;

function parseOpeningFence(line: string): { marker: string; info: string } | null {
  const match = openingFence.exec(line);
  if (!match) return null;
  const marker = match[2];
  const info = match[3] ?? '';
  if (marker[0] === '\x60' && info.includes('\x60')) return null;
  return { marker, info };
}

function closesFence(line: string, fence: OpenFence): boolean {
  const match = closingFence.exec(line);
  return Boolean(match && match[1][0] === fence.marker && match[1].length >= fence.length);
}

function fenceKind(info: string): 'chart' | 'ui' | 'prompt' | 'text' {
  const language = (info.trim().split(/\s+/)[0] ?? '').toLowerCase();
  if (language === 'chart' || language === 'ui' || language === 'prompt') return language;
  return 'text';
}

/** Split a page-section body into Markdown, chart, ui, and page-only prompt segments. */
export function splitPageBodySegments(source: string): PageBodySegment[] {
  const lines = source.replace(/\r\n?/g, '\n').split('\n');
  const segments: PageBodySegment[] = [];
  let chartIndex = 0;
  let uiIndex = 0;
  let promptIndex = 0;
  let textLines: string[] = [];
  let textStartLine = 0;
  let open: OpenFence | null = null;

  const pushText = (line: string, lineIndex: number): void => {
    if (!textLines.length) textStartLine = lineIndex;
    textLines.push(line);
  };

  const flushText = (): void => {
    if (!textLines.length) return;
    const raw = textLines.join('\n');
    // The leading blank lines are trimmed from the Markdown, so the segment
    // starts at the first line that carries text.
    const leading = raw.length - raw.replace(/^\n+/, '').length;
    const markdown = raw.replace(/^\n+|\n+$/g, '');
    if (markdown.trim()) segments.push({ kind: 'text', markdown, startLine: textStartLine + leading });
    textLines = [];
  };

  const emitFence = (fence: OpenFence, closed: boolean): void => {
    if (fence.kind === 'chart') {
      segments.push({ kind: 'chart', raw: fence.content.join('\n'), index: chartIndex, closed, startLine: fence.startLine });
      chartIndex += 1;
    } else if (fence.kind === 'ui') {
      segments.push({ kind: 'ui', raw: fence.content.join('\n'), index: uiIndex, closed, startLine: fence.startLine });
      uiIndex += 1;
    } else if (fence.kind === 'prompt') {
      segments.push({ kind: 'prompt', text: fence.content.join('\n'), index: promptIndex, closed, startLine: fence.startLine });
      promptIndex += 1;
    }
  };

  for (let lineIndex = 0; lineIndex < lines.length; lineIndex += 1) {
    const line = lines[lineIndex];

    if (open) {
      if (closesFence(line, open)) {
        if (open.kind === 'text') {
          pushText(line, lineIndex);
        } else {
          flushText();
          emitFence(open, true);
        }
        open = null;
      } else if (open.kind === 'text') {
        pushText(line, lineIndex);
      } else {
        open.content.push(line);
      }
      continue;
    }

    const opening = parseOpeningFence(line);
    if (!opening) {
      pushText(line, lineIndex);
      continue;
    }

    const kind = fenceKind(opening.info);
    if (kind === 'text') {
      // A plain fence stays in the Markdown text.
      pushText(line, lineIndex);
      open = { kind: 'text', marker: opening.marker[0], length: opening.marker.length, content: [], startLine: lineIndex };
      continue;
    }
    flushText();
    open = { kind, marker: opening.marker[0], length: opening.marker.length, content: [], startLine: lineIndex };
  }

  if (open && open.kind !== 'text') {
    flushText();
    emitFence(open, false);
  }
  flushText();
  return segments;
}
