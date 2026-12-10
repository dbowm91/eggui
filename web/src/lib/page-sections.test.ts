import { describe, expect, it } from 'vitest';
import { deleteSection, duplicateSection, moveSection, sectionAnchor, splitPageSections } from './page-sections';

const headings = (body: string) => splitPageSections(body).filter(section => section.headingKey !== null);
const keyFor = (body: string, title: string, occurrence = 1) => {
  const found = headings(body).filter(section => section.headingText === title)[occurrence - 1];
  if (!found?.headingKey) throw new Error('Heading not found: ' + title);
  return found.headingKey;
};

const rustFenceFixture = '\x60\x60\x60md\n# Target\nignore this heading\n\x60\x60\x60\n\n# Target\nold\n# Next\nkeep\n';

describe('splitPageSections server parity', () => {
  it('ports the Rust missing, duplicate, and ordinary section boundary fixtures', () => {
    const missing = '# First\nbody\n';
    expect(headings(missing).map(section => [section.startOffset, section.endOffset])).toEqual([[0, missing.length]]);
    expect(headings(missing).some(section => section.headingText === 'Missing')).toBe(false);

    const duplicate = '# First\none\n# First\ntwo\n';
    expect(headings(duplicate).map(section => duplicate.slice(section.startOffset, section.endOffset))).toEqual([
      '# First\none\n', '# First\ntwo\n'
    ]);

    const ordinary = '# First\nold\n# Next\nkeep\n';
    expect(headings(ordinary).map(section => ordinary.slice(section.startOffset, section.endOffset))).toEqual([
      '# First\nold\n', '# Next\nkeep\n'
    ]);
  });

  it('ports the Rust fenced-target fixture and ignores headings until a matching fence closes', () => {
    const sections = splitPageSections(rustFenceFixture);
    expect(sections.filter(section => section.headingKey).map(section => section.headingText)).toEqual(['Target', 'Next']);
    const target = sections.find(section => section.headingText === 'Target');
    expect(target && rustFenceFixture.slice(target.startOffset, target.endOffset)).toBe('# Target\nold\n');
    expect(sections[0].headingKey).toBeNull();
    expect(rustFenceFixture.slice(0, sections[0].endOffset)).toContain('# Target\nignore this heading');
  });

  it('recognizes tilde fences and requires the same marker and at least the opening count to close', () => {
    const body = '~~~~md\n# Hidden one\n\x60\x60\x60\x60\n# Hidden two\n~~~\n# Hidden three\n~~~~~\n# Visible\nbody\n';
    expect(headings(body).map(section => section.headingText)).toEqual(['Visible']);
  });

  it('requires a space or ASCII whitespace after one to six hashes', () => {
    const body = '##NoSpace\n####### Too many\n# Yes\n##\tAlso yes\n';
    expect(headings(body).map(section => section.headingText)).toEqual(['Yes', 'Also yes']);
  });

  it('recognizes a heading at end of body without requiring a final newline', () => {
    const body = '# End';
    expect(headings(body)).toMatchObject([{ headingText: 'End', startLine: 1, endLine: 2, bodyStart: body.length, bodyEnd: body.length }]);
  });

  it('preserves CRLF source offsets and nested server-style section boundaries', () => {
    const body = '# A\r\nbody\r\n## B\r\nb\r\n### C\r\nc\r\n## D\r\nd\r\n# E\r\ne';
    const sections = headings(body);
    expect(sections.map(section => [section.headingText, section.startLine, section.endLine])).toEqual([
      ['A', 1, 9], ['B', 3, 7], ['C', 5, 7], ['D', 7, 9], ['E', 9, 11]
    ]);
    expect(sections.map(section => body.slice(section.startOffset, section.endOffset))).toEqual([
      '# A\r\nbody\r\n## B\r\nb\r\n### C\r\nc\r\n## D\r\nd\r\n',
      '## B\r\nb\r\n### C\r\nc\r\n',
      '### C\r\nc\r\n',
      '## D\r\nd\r\n',
      '# E\r\ne'
    ]);
  });

  it('assigns distinct occurrence keys to identical headings and keeps keys stable above unrelated edits', () => {
    const body = '# Same\none\n# Same\ntwo\n';
    const first = keyFor(body, 'Same', 1);
    const second = keyFor(body, 'Same', 2);
    expect(first).not.toBe(second);
    expect(keyFor('## Added\nintro\n' + body, 'Same', 1)).toBe(first);
    expect(keyFor(body, 'Same', 2)).not.toBe(first);
  });
});

describe('section draft operations', () => {
  it('moves a whole sibling subtree while preserving its bytes, including CRLF', () => {
    const body = '# Alpha\r\na\r\n## Child\r\nchild\r\n# Beta\r\nb\r\n# Gamma\r\ng\r\n';
    const beta = keyFor(body, 'Beta');
    expect(moveSection(body, beta, -1)).toBe('# Beta\r\nb\r\n# Alpha\r\na\r\n## Child\r\nchild\r\n# Gamma\r\ng\r\n');
    expect(moveSection(body, keyFor(body, 'Alpha'), -1)).toBe(body);
  });

  it('moves nested sections only among siblings with the same parent', () => {
    const body = '# Parent\n## One\n1\n## Two\n2\n# Other\nother\n';
    expect(moveSection(body, keyFor(body, 'Two'), -1)).toBe('# Parent\n## Two\n2\n## One\n1\n# Other\nother\n');
    expect(moveSection(body, keyFor(body, 'Two'), 1)).toBe(body);
    expect(moveSection(body, keyFor(body, 'Parent'), 1)).toBe('# Other\nother\n# Parent\n## One\n1\n## Two\n2\n');
  });

  it('deletes exactly the chosen section subtree and leaves sibling bytes unchanged', () => {
    const body = '# One\none\n## Child\nchild\n# Two\ntwo\n';
    expect(deleteSection(body, keyFor(body, 'One'))).toBe('# Two\ntwo\n');
    expect(deleteSection(body, 'missing-key')).toBe(body);
  });

  it('duplicates the selected section subtree adjacent to its original', () => {
    const body = '# One\none\n## Child\nchild\n# Two\ntwo\n';
    expect(duplicateSection(body, keyFor(body, 'One'))).toBe(
      '# One\none\n## Child\nchild\n# One\none\n## Child\nchild\n# Two\ntwo\n'
    );
    expect(duplicateSection('# End', keyFor('# End', 'End'))).toBe('# End\n# End');
  });

  it('creates stable, unique slug anchors from heading keys', () => {
    const body = '# Hello World\n## Hello World\n# Hello World\n# 雪\n';
    const [first, second, repeated, unicode] = headings(body).map(section => sectionAnchor(section.headingKey!));
    expect(first).toBe('sec-hello-world-1');
    expect(second).toBe('sec-hello-world-2');
    expect(repeated).toBe('sec-hello-world-3');
    expect(unicode).toBe('sec-u96ea-1');
  });
});
