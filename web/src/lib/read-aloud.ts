// Speech projection for manual read-aloud. Pure functions so the spoken text
// can be tested without a browser: Markdown syntax, code, HTML, citation
// markers, link metadata and URLs never reach the provider.

/** Server-side read-aloud text limit (characters, not bytes). */
export const SPEECH_TEXT_MAX_CHARS = 4096;

type ContentPart = Record<string, unknown>;

/**
 * Remove fenced code blocks entirely, including the `chart` and `ui` fences
 * the chat renders specially and a fence that is still open at the end.
 */
function stripFencedCode(source: string): string {
  const lines = source.replace(/\r\n?/g, '\n').split('\n');
  const kept: string[] = [];
  let fence: { marker: string; length: number } | null = null;
  for (const line of lines) {
    if (fence) {
      const close = /^ {0,3}(`{3,}|~{3,})[ \t]*$/.exec(line);
      if (close && close[1][0] === fence.marker && close[1].length >= fence.length) {
        fence = null;
      }
      continue;
    }
    const open = /^ {0,3}(`{3,}|~{3,})(.*)$/.exec(line);
    if (open) {
      const marker = open[1];
      const info = open[2] ?? '';
      // CommonMark: a backtick fence's info string cannot contain a backtick.
      if (marker[0] === '`' && info.includes('`')) {
        kept.push(line);
        continue;
      }
      fence = { marker: marker[0], length: marker.length };
      continue;
    }
    kept.push(line);
  }
  return kept.join('\n');
}

function stripBlockSyntax(raw: string): string {
  const trimmed = raw.replace(/\s+$/, '');
  if (/^\s{0,3}(?:(?:-\s*){3,}|(?:\*\s*){3,}|(?:_\s*){3,})$/.test(trimmed)) return '';
  if (/^\s{0,3}\[[^\]\n]+\]:\s*\S+.*$/.test(trimmed)) return '';
  if (/^\s*\|?\s*:?-{3,}:?\s*(?:\|\s*:?-{3,}:?\s*)+\|?\s*$/.test(trimmed)) return '';
  if (/^\s*\|?\s*:?-{3,}:?\s*\|?\s*$/.test(trimmed)) return '';

  let line = trimmed;
  for (let pass = 0; pass < 4; pass += 1) {
    const before = line;
    line = line.replace(/^\s{0,3}>\s?/, '');
    line = line.replace(/^\s{0,3}#{1,6}(?:\s+|$)/, '');
    line = line.replace(/^\s{0,3}(?:[-*+]|\d{1,9}[.)])\s+(?:\[[ xX]\]\s+)?/, '');
    if (line === before) break;
  }
  line = line.replace(/\s+#+\s*$/, '');
  return line.replace(/\|/g, ' ');
}

function stripInlineSyntax(source: string): string {
  let text = source;
  // Comments and HTML tags are markup, not prose.
  text = text.replace(/<!--[\s\S]*?-->/g, ' ');
  text = text.replace(/<[^>\n]+>/g, ' ');
  // Images are visual; their alt text and URL are metadata.
  text = text.replace(/!\[[^\]\n]*\]\([^)\n]*\)/g, ' ');
  text = text.replace(/!\[[^\]\n]*\]\[[^\]\n]*\]/g, ' ');
  // Citation markers are replaced by rendered chips in the UI, never spoken.
  text = text.replace(/\[source:[A-Za-z0-9_-]+\]/gi, ' ');
  // Keep a link's readable label; drop its URL and title.
  text = text.replace(/\[([^\]\n]+)\]\((?:[^()\n]|\([^)]*\))*\)/g, '$1');
  text = text.replace(/\[([^\]\n]+)\]\[[^\]\n]*\]/g, '$1');
  // Autolinks that survived tag stripping and bare URLs are not spoken.
  text = text.replace(/\b(?:https?:\/\/|www\.)[^\s<>()]+/gi, ' ');
  // Inline code keeps its readable content without the backticks.
  text = text.replace(/`+([^`\n]*?)`+/g, '$1');
  // Emphasis markers.
  text = text.replace(/(^|[^\w])__(?=\S)([\s\S]*?\S)__(?=$|[^\w])/gm, '$1$2');
  text = text.replace(/(^|[^\w])_(?=\S)([^_\n]*?\S)_(?=$|[^\w])/gm, '$1$2');
  text = text.replace(/\*\*(?=\S)([\s\S]*?\S)\*\*/g, '$1');
  text = text.replace(/\*(?=\S)([^*\n]*?\S)\*/g, '$1');
  text = text.replace(/~~(?=\S)([\s\S]*?\S)~~/g, '$1');
  return text;
}

function markdownToSpeech(source: string): string {
  if (typeof source !== 'string' || !source.trim()) return '';
  const withoutCode = stripFencedCode(source);
  const prose = withoutCode
    .split('\n')
    .map(stripBlockSyntax)
    .join('\n');
  const text = stripInlineSyntax(prose)
    .replace(/\s+/g, ' ')
    .trim();
  return /[\p{L}\p{N}]/u.test(text) ? text : '';
}

function parseContentParts(value: string): ContentPart[] | null {
  const trimmed = value.trim();
  if (!trimmed.startsWith('[')) return null;
  try {
    const parsed = JSON.parse(trimmed) as unknown;
    if (!Array.isArray(parsed)) return null;
    if (!parsed.every(part => part !== null && typeof part === 'object' && !Array.isArray(part))) return null;
    return parsed as ContentPart[];
  } catch {
    return null;
  }
}

/**
 * Project a stored assistant message's visible final prose into speech text.
 * Only `type: 'text'` parts are read; reasoning, tool, document, attachment,
 * widget, research and usage parts are ignored. Plain text passes through the
 * same Markdown projection.
 */
export function messageSpeechText(contentJsonOrText: string): string {
  if (typeof contentJsonOrText !== 'string' || !contentJsonOrText.trim()) return '';
  const parts = parseContentParts(contentJsonOrText);
  const prose = parts
    ? parts
        .filter(part => part.type === 'text' && typeof part.text === 'string')
        .map(part => part.text as string)
        .join('\n\n')
    : contentJsonOrText;
  return markdownToSpeech(prose);
}

/**
 * Project a Space page's title and Markdown body into speech text. Code
 * fences, raw Markdown, HTML, citation markers and URLs are excluded.
 */
export function pageSpeechText(title: string, markdown: string): string {
  const heading = markdownToSpeech(title ?? '');
  const body = markdownToSpeech(markdown ?? '');
  if (!heading) return body;
  if (!body) return heading;
  const separator = /[.!?…:;]$/.test(heading) ? ' ' : '. ';
  return `${heading}${separator}${body}`;
}
