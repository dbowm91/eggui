import { chartSummary, parseChartSpec } from './chart-spec';
import { parseA2UI } from './widgets/a2ui';
import { sha256Hex } from './sha256';

export type TextMessageSegment = { kind: 'text'; markdown: string };
export type ChartMessageSegment = {
  kind: 'chart';
  raw: string;
  index: number;
  /** False while the fence is still open during streaming. */
  closed: boolean;
};
export type UiMessageSegment = {
  kind: 'ui';
  raw: string;
  index: number;
  /** False while the fence is still open during streaming. */
  closed: boolean;
};
export type MessageSegment = TextMessageSegment | ChartMessageSegment | UiMessageSegment;

const openingFence = /^( {0,3})(`{3,}|~{3,})(.*)$/;
const closingFence = /^ {0,3}(`{3,}|~{3,})[ \t]*$/;

type OpenFence = {
  kind: 'text' | 'chart' | 'ui';
  marker: string;
  length: number;
  content: string[];
};

function isClosingFence(line: string, fence: OpenFence): boolean {
  const match = closingFence.exec(line);
  return Boolean(match && match[1][0] === fence.marker && match[1].length >= fence.length);
}

function isOpeningFence(line: string): { marker: string; info: string } | null {
  const match = openingFence.exec(line);
  if (!match) return null;
  const marker = match[2];
  const info = match[3] ?? '';
  // CommonMark: a backtick fence's info string cannot contain a backtick.
  if (marker[0] === '`' && info.includes('`')) return null;
  return { marker, info: info.trim() };
}

/**
 * Split assistant Markdown into ordered prose and `chart` fence segments.
 *
 * Non-chart fences, including `ui`, stay in the text so the Markdown renderer
 * keeps showing them as ordinary code blocks. A chart fence nested inside any
 * other fence is text, never a chart.
 */
export function splitMessageSegments(source: string): MessageSegment[] {
  const normalized = source.replace(/\r\n?/g, '\n');
  const lines = normalized.split('\n');
  const segments: MessageSegment[] = [];
  let textLines: string[] = [];
  let open: OpenFence | null = null;
  let chartIndex = 0;
  let uiIndex = 0;

  const flushText = () => {
    const markdown = textLines.join('\n').replace(/^\n+|\n+$/g, '');
    if (markdown.trim()) segments.push({ kind: 'text', markdown });
    textLines = [];
  };

  const pushChart = (fence: OpenFence, closed: boolean) => {
    segments.push({
      kind: 'chart',
      raw: fence.content.join('\n'),
      index: chartIndex,
      closed
    });
    chartIndex += 1;
  };

  const pushUi = (fence: OpenFence, closed: boolean) => {
    segments.push({
      kind: 'ui',
      raw: fence.content.join('\n'),
      index: uiIndex,
      closed
    });
    uiIndex += 1;
  };

  for (const line of lines) {
    if (open) {
      if (isClosingFence(line, open)) {
        if (open.kind === 'chart') pushChart(open, true);
        else if (open.kind === 'ui') pushUi(open, true);
        else textLines.push(...open.content, line);
        open = null;
      } else {
        open.content.push(line);
      }
      continue;
    }

    const opening = isOpeningFence(line);
    const language = opening ? (opening.info.split(/\s+/)[0] ?? '').toLowerCase() : '';
    if (opening && (language === 'chart' || language === 'ui')) {
      flushText();
      open = {
        kind: language === 'chart' ? 'chart' : 'ui',
        marker: opening.marker[0],
        length: opening.marker.length,
        content: []
      };
      continue;
    }
    if (opening) {
      textLines.push(line);
      open = { kind: 'text', marker: opening.marker[0], length: opening.marker.length, content: [] };
      continue;
    }
    textLines.push(line);
  }

  if (open) {
    if (open.kind === 'chart') pushChart(open, false);
    else if (open.kind === 'ui') pushUi(open, false);
    else textLines.push(...open.content);
  }
  flushText();

  return segments;
}

/** Prose only, for citation scanning; chart payloads never become sources. */
export function messageSourceText(source: string): string {
  return splitMessageSegments(source)
    .filter((segment): segment is TextMessageSegment => segment.kind === 'text')
    .map(segment => segment.markdown)
    .join('\n\n');
}

/** Stable memoization key for one chart segment. */
export function chartSegmentKey(messageId: string, index: number, raw: string): string {
  return `${messageId}:${index}:${sha256Hex(raw)}`;
}

/** Stable memoization key for a chart or widget segment without key collisions. */
export function widgetSegmentKey(
  kind: 'chart' | 'ui',
  messageId: string,
  index: number,
  raw: string
): string {
  return `${messageId}:${kind}:${index}:${sha256Hex(raw)}`;
}

/**
 * Text copied by "Copy message": visible prose plus compact chart summaries.
 * The JSON payload never leaves the chart renderer through this path.
 */
export function messageCopyText(
  source: string,
  attachments: Array<{ attachment_id?: string; id?: string; name?: string }> = []
): string {
  const segments = splitMessageSegments(source);
  if (!segments.some(segment => segment.kind === 'chart' || segment.kind === 'ui')) return source;
  const parts = segments.map(segment => {
    if (segment.kind === 'text') return segment.markdown;
    if (segment.kind === 'chart') {
      if (!segment.closed) return '[chart: incomplete]';
      const parsed = parseChartSpec(segment.raw);
      if (!parsed.ok) return '[chart omitted]';
      const sourceId = parsed.spec.query?.source.attachment_id;
      const sourceName = sourceId
        ? attachments.find(attachment => (attachment.attachment_id ?? attachment.id) === sourceId)?.name
        : undefined;
      return chartSummary(parsed.spec, sourceName);
    }
    if (!segment.closed) return '[widget: incomplete]';
    const parsed = parseA2UI(segment.raw);
    if (!parsed.surfaces.length) return '[widget omitted]';
    const count = parsed.surfaces.reduce(
      (total, surface) => total + Object.keys(surface.components).length,
      0
    );
    return `[interactive widget: ${count} component${count === 1 ? '' : 's'}]`;
  });
  return parts.map(part => part.trim()).filter(Boolean).join('\n\n');
}

/** A chart fence as a code block when the per-message chart cap is reached. */
export function segmentChartSummary(raw: string): string {
  const parsed = parseChartSpec(raw);
  return parsed.ok ? chartSummary(parsed.spec) : '[chart omitted]';
}
