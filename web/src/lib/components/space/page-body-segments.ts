import { splitMessageSegments, type MessageSegment } from '../../markdown-segments';

export type PromptPageBodySegment = {
  kind: 'prompt';
  text: string;
  index: number;
  closed: boolean;
};

export type PageBodySegment = MessageSegment | PromptPageBodySegment;

type Fence = {
  marker: string;
  length: number;
  startLine: number;
  prompt: boolean;
  content: string[];
};

type PromptBlock = {
  startLine: number;
  endLine: number;
  text: string;
  closed: boolean;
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

function closesFence(line: string, fence: Fence): boolean {
  const match = closingFence.exec(line);
  return Boolean(match && match[1][0] === fence.marker && match[1].length >= fence.length);
}

/** Split a page-section body into Markdown, chart, ui, and page-only prompt segments. */
export function splitPageBodySegments(source: string): PageBodySegment[] {
  const lines = source.replace(/\r\n?/g, '\n').split('\n');
  const prompts: PromptBlock[] = [];
  let open: Fence | null = null;

  for (let lineIndex = 0; lineIndex < lines.length; lineIndex += 1) {
    const line = lines[lineIndex];
    if (open) {
      if (closesFence(line, open)) {
        if (open.prompt) {
          prompts.push({
            startLine: open.startLine,
            endLine: lineIndex + 1,
            text: open.content.join('\n'),
            closed: true
          });
        }
        open = null;
      } else if (open.prompt) {
        open.content.push(line);
      }
      continue;
    }

    const opening = parseOpeningFence(line);
    if (!opening) continue;
    open = {
      marker: opening.marker[0],
      length: opening.marker.length,
      startLine: lineIndex,
      prompt: opening.info.trim() === 'prompt',
      content: []
    };
  }

  if (open?.prompt) {
    prompts.push({
      startLine: open.startLine,
      endLine: lines.length,
      text: open.content.join('\n'),
      closed: false
    });
  }

  const segments: PageBodySegment[] = [];
  let chartIndex = 0;
  let uiIndex = 0;
  let promptIndex = 0;

  const appendMarkdown = (markdown: string) => {
    for (const segment of splitMessageSegments(markdown)) {
      if (segment.kind === 'chart') {
        segments.push({ ...segment, index: chartIndex });
        chartIndex += 1;
      } else if (segment.kind === 'ui') {
        segments.push({ ...segment, index: uiIndex });
        uiIndex += 1;
      } else {
        segments.push(segment);
      }
    }
  };

  let cursor = 0;
  for (const prompt of prompts) {
    appendMarkdown(lines.slice(cursor, prompt.startLine).join('\n'));
    segments.push({
      kind: 'prompt',
      text: prompt.text,
      index: promptIndex,
      closed: prompt.closed
    });
    promptIndex += 1;
    cursor = prompt.endLine;
  }
  appendMarkdown(lines.slice(cursor).join('\n'));
  return segments;
}
