export type InlineToken =
  | { kind: 'text'; text: string }
  | { kind: 'strong'; text: string }
  | { kind: 'em'; text: string }
  | { kind: 'code'; text: string }
  | { kind: 'link'; text: string; href: string };

const inlinePattern = /(\[[^\]\n]{1,300}\]\((https?:\/\/[^\s)]{1,2000})\))|(\*\*([^*\n]{1,2000})\*\*)|(`([^`\n]{1,2000})`)|(\*([^*\n]{1,2000})\*)/g;

/**
 * A deliberately small Markdown subset for the Text component: bold, italic,
 * inline code and http/https links. Everything else stays literal text.
 */
export function parseInlineText(source: string): InlineToken[] {
  const tokens: InlineToken[] = [];
  let cursor = 0;
  inlinePattern.lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = inlinePattern.exec(source)) !== null) {
    const index = match.index ?? 0;
    if (index > cursor) tokens.push({ kind: 'text', text: source.slice(cursor, index) });
    if (match[2]) {
      tokens.push({ kind: 'link', text: match[1].slice(1, match[1].indexOf(']')), href: match[2] });
    } else if (match[4]) {
      tokens.push({ kind: 'strong', text: match[4] });
    } else if (match[6]) {
      tokens.push({ kind: 'code', text: match[6] });
    } else if (match[8]) {
      tokens.push({ kind: 'em', text: match[8] });
    }
    cursor = index + match[0].length;
  }
  if (cursor < source.length) tokens.push({ kind: 'text', text: source.slice(cursor) });
  return tokens;
}
