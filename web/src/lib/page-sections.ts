export type PageSection = {
  headingKey: string | null;
  headingText: string | null;
  level: number | null;
  startLine: number;
  /** One-based, exclusive end line. */
  endLine: number;
  /** Source offsets use JavaScript string indices and preserve CRLF bytes. */
  startOffset: number;
  endOffset: number;
  bodyStart: number;
  bodyEnd: number;
  parentHeadingKey: string | null;
};

type SourceLine = { start: number; end: number; number: number; content: string };
type Heading = SourceLine & { level: number; text: string; key: string };

function sourceLines(body: string): SourceLine[] {
  const lines: SourceLine[] = [];
  let start = 0;
  let number = 1;
  while (start < body.length) {
    const newline = body.indexOf('\n', start);
    const end = newline < 0 ? body.length : newline + 1;
    let content = body.slice(start, newline < 0 ? body.length : newline);
    if (content.endsWith('\r')) content = content.slice(0, -1);
    lines.push({ start, end, number, content });
    start = end;
    number += 1;
  }
  return lines;
}

function fenceMarker(line: string): { marker: string; count: number } | null {
  let spaces = 0;
  while (line[spaces] === ' ') spaces += 1;
  if (spaces > 3) return null;
  const text = line.slice(spaces);
  const marker = text[0];
  if (marker !== '\x60' && marker !== '~') return null;
  let count = 0;
  while (text[count] === marker) count += 1;
  return count >= 3 ? { marker, count } : null;
}

function headingFromLine(line: string): { level: number; text: string } | null {
  let spaces = 0;
  while (line[spaces] === ' ') spaces += 1;
  if (spaces > 3) return null;
  const text = line.slice(spaces);
  let level = 0;
  while (text[level] === '#') level += 1;
  if (level < 1 || level > 6 || !/[\t\v\f ]/.test(text[level] ?? '')) return null;
  let heading = text.slice(level).trim();
  const closing = heading.match(/ (#+)$/);
  if (closing) heading = heading.slice(0, heading.lastIndexOf(' ')).trimEnd();
  return heading ? { level, text: heading } : null;
}

function normalizeHeading(text: string): string {
  return text.normalize('NFKC').trim().replace(/\s+/g, ' ').toLowerCase();
}

function makeHeadingKey(level: number, normalized: string, occurrence: number): string {
  return String(level) + '|' + normalized + '|' + String(occurrence);
}

/** Split a Markdown body using the server page-section heading and fence rules. */
export function splitPageSections(body: string): PageSection[] {
  const lines = sourceLines(body);
  const headings: Heading[] = [];
  const occurrences = new Map<string, number>();
  let fence: { marker: string; count: number } | null = null;

  for (const line of lines) {
    const marker = fenceMarker(line.content);
    if (marker) {
      if (fence) {
        if (marker.marker === fence.marker && marker.count >= fence.count) fence = null;
      } else {
        fence = marker;
      }
      continue;
    }
    if (fence) continue;
    const parsed = headingFromLine(line.content);
    if (!parsed) continue;
    const normalized = normalizeHeading(parsed.text);
    const occurrence = (occurrences.get(normalized) ?? 0) + 1;
    occurrences.set(normalized, occurrence);
    headings.push({ ...line, ...parsed, key: makeHeadingKey(parsed.level, normalized, occurrence) });
  }

  const sections: PageSection[] = [];
  if (!headings.length || headings[0].start > 0) {
    const preambleEnd = headings[0]?.start ?? body.length;
    const endLine = headings[0]?.number ?? lines.length + 1;
    sections.push({
      headingKey: null,
      headingText: null,
      level: null,
      startLine: 1,
      endLine,
      startOffset: 0,
      endOffset: preambleEnd,
      bodyStart: 0,
      bodyEnd: preambleEnd,
      parentHeadingKey: null
    });
  }

  const parents: Heading[] = [];
  for (let index = 0; index < headings.length; index += 1) {
    const heading = headings[index];
    while (parents.length && parents[parents.length - 1].level >= heading.level) parents.pop();
    const parentHeadingKey = parents[parents.length - 1]?.key ?? null;
    const nextBoundary = headings.slice(index + 1).find(next => next.level <= heading.level);
    const endOffset = nextBoundary?.start ?? body.length;
    const endLine = nextBoundary?.number ?? lines.length + 1;
    sections.push({
      headingKey: heading.key,
      headingText: heading.text,
      level: heading.level,
      startLine: heading.number,
      endLine,
      startOffset: heading.start,
      endOffset,
      bodyStart: heading.end,
      bodyEnd: endOffset,
      parentHeadingKey
    });
    parents.push(heading);
  }

  return sections;
}

function sectionByKey(body: string, key: string): PageSection | undefined {
  return splitPageSections(body).find(section => section.headingKey === key);
}

/** Move one section by one position among its same-level siblings. */
export function moveSection(body: string, key: string, delta: number): string {
  if (!Number.isFinite(delta) || delta === 0) return body;
  const sections = splitPageSections(body).filter(section => section.headingKey !== null);
  const section = sections.find(candidate => candidate.headingKey === key);
  if (!section) return body;
  const siblings = sections.filter(candidate => candidate.parentHeadingKey === section.parentHeadingKey);
  const index = siblings.findIndex(candidate => candidate.headingKey === key);
  const other = siblings[index + (delta < 0 ? -1 : 1)];
  if (!other) return body;
  const first = index < siblings.indexOf(other) ? section : other;
  const second = first === section ? other : section;
  if (first.endOffset !== second.startOffset) return body;
  const firstBytes = body.slice(first.startOffset, first.endOffset);
  const secondBytes = body.slice(second.startOffset, second.endOffset);
  return body.slice(0, first.startOffset) + secondBytes + firstBytes + body.slice(second.endOffset);
}

/** Remove a heading and its nested body, leaving the next sibling untouched. */
export function deleteSection(body: string, key: string): string {
  const section = sectionByKey(body, key);
  if (!section || section.headingKey === null) return body;
  return body.slice(0, section.startOffset) + body.slice(section.endOffset);
}

/** Duplicate the complete heading subtree immediately after its original. */
export function duplicateSection(body: string, key: string): string {
  const section = sectionByKey(body, key);
  if (!section || section.headingKey === null) return body;
  const bytes = body.slice(section.startOffset, section.endOffset);
  const separator = section.endOffset > 0 && body[section.endOffset - 1] !== '\n' ? '\n' : '';
  return body.slice(0, section.endOffset) + separator + bytes + body.slice(section.endOffset);
}

/** Return the stable DOM fragment identifier for a heading key. */
export function sectionAnchor(key: string): string {
  const separator = key.indexOf('|');
  const finalSeparator = key.lastIndexOf('|');
  const normalized = separator >= 0 && finalSeparator > separator ? key.slice(separator + 1, finalSeparator) : key;
  const rawOccurrence = finalSeparator > separator ? Number(key.slice(finalSeparator + 1)) : 1;
  let slug = '';
  for (const character of normalized.normalize('NFD').replace(/\p{M}/gu, '')) {
    if (/[a-z0-9]/i.test(character)) {
      slug += character.toLowerCase();
    } else if (/[\p{L}\p{N}]/u.test(character)) {
      slug += 'u' + (character.codePointAt(0) ?? 0).toString(16);
    } else if (slug && !slug.endsWith('-')) {
      slug += '-';
    }
  }
  slug = slug.replace(/^-+|-+$/g, '') || 'section';
  const occurrence = Number.isFinite(rawOccurrence) && rawOccurrence > 0 ? rawOccurrence : 1;
  return 'sec-' + slug + '-' + occurrence;
}
