import { describe, expect, it } from 'vitest';
import {
  insertPageBlockAfter,
  pageBlockPlainText,
  pageBlockSource,
  parsePageBlocks,
  removePageBlock,
  replacePageBlock
} from './page-blocks';

const roundTrip = (body: string): string =>
  parsePageBlocks(body).map(block => block.before + block.source + block.after).join('');

const fence = '\x60\x60\x60';

describe('parsePageBlocks', () => {
  it('round-trips empty, whitespace, ordinary, CRLF, unterminated, and typed-fence bodies', () => {
    const bodies = [
      '',
      ' \t\n\n  ',
      '# Heading\nA paragraph',
      '# Heading\n\nA paragraph\n\n- item\n',
      '# Title\r\n\r\nparagraph\r\nsecond',
      'alpha\n# beta',
      fence + 'chart\nx\n' + fence + '\n\n' + fence + 'prompt\ny\n' + fence + '\n\n' + fence + 'ui\nz\n' + fence
    ];
    for (const body of bodies) expect(roundTrip(body)).toBe(body);
  });

  it('parses a heading level, inline text, plain text, line, and offsets', () => {
    const body = '## Hello **world** ###\n\nnext';
    const heading = parsePageBlocks(body)[0];
    expect(heading).toMatchObject({
      kind: 'heading', level: 2, inline: 'Hello **world**', text: 'Hello world', line: 0, endLine: 0,
      startOffset: 0, endOffset: body.indexOf('\n'), source: '## Hello **world** ###'
    });
  });

  it('keeps a three-line paragraph as one block with normalized inline newlines', () => {
    const blocks = parsePageBlocks('one\ntwo\nthree\n# next');
    expect(blocks[0]).toMatchObject({ kind: 'paragraph', inline: 'one\ntwo\nthree', line: 0, endLine: 2 });
  });

  it('parses each bulleted item as its own block with its original marker', () => {
    const blocks = parsePageBlocks('- one\n- two\n- three');
    expect(blocks).toHaveLength(3);
    expect(blocks.map(block => [block.kind, block.marker, block.inline])).toEqual([
      ['bulleted', '- ', 'one'], ['bulleted', '- ', 'two'], ['bulleted', '- ', 'three']
    ]);
  });

  it('keeps each numbered list item marker including its number', () => {
    const blocks = parsePageBlocks('1. one\n2. two\n3. three');
    expect(blocks.map(block => block.marker)).toEqual(['1. ', '2. ', '3. ']);
  });

  it('parses unchecked and checked checklist text without the marker', () => {
    const blocks = parsePageBlocks('- [ ] todo\n* [X] done');
    expect(blocks.map(block => ({ kind: block.kind, checked: block.checked, text: block.text, marker: block.marker }))).toEqual([
      { kind: 'checklist', checked: false, text: 'todo', marker: '- ' },
      { kind: 'checklist', checked: true, text: 'done', marker: '* ' }
    ]);
  });

  it('joins consecutive quote lines after removing their prefixes', () => {
    const quote = parsePageBlocks('> first\n> second\nparagraph')[0];
    expect(quote).toMatchObject({ kind: 'quote', inline: 'first\nsecond', text: 'first\nsecond', line: 0, endLine: 1 });
  });

  it('recognizes chart, ordinary code, and ui fences as their block kinds', () => {
    const blocks = parsePageBlocks(fence + 'chart\nx\n' + fence + '\n' + fence + 'ts\nx\n' + fence + '\n' + fence + 'ui\nx\n' + fence);
    expect(blocks.map(block => [block.kind, block.inline, block.marker])).toEqual([
      ['chart', '', fence + 'chart'], ['code', '', fence + 'ts'], ['widget', '', fence + 'ui']
    ]);
  });

  it('groups consecutive pipe-starting lines into one table block', () => {
    const table = parsePageBlocks('| a | b |\n| - | - |\n| c | d |')[0];
    expect(table).toMatchObject({ kind: 'table', inline: '', text: '', line: 0, endLine: 2 });
  });
});

describe('page block edits and serialization', () => {
  it('replaces only the selected block source bytes', () => {
    const body = 'before\n\n# target\n\nend';
    const heading = parsePageBlocks(body).find(block => block.kind === 'heading');
    expect(heading).toBeDefined();
    expect(replacePageBlock(body, heading!, '# changed')).toBe('before\n\n# changed\n\nend');
  });

  it('removes a block, collapses its surrounding whitespace, and leaves a round-trippable body', () => {
    const body = '# one\n\n# remove\n\n# three\n';
    const block = parsePageBlocks(body)[1];
    const result = removePageBlock(body, block);
    expect(result).toBe('# one\n# three\n');
    expect(roundTrip(result)).toBe(result);
  });

  it('inserts a block on its own line directly after the selected block', () => {
    const body = '# first\n# second';
    const first = parsePageBlocks(body)[0];
    expect(insertPageBlockAfter(body, first, '## added')).toBe('# first\n## added\n# second');
  });

  it('serializes every kind with the requested marker and options', () => {
    expect([
      pageBlockSource('heading', 'title', { level: 3 }),
      pageBlockSource('paragraph', 'text'),
      pageBlockSource('bulleted', 'item', { marker: '* ' }),
      pageBlockSource('numbered', 'item', { marker: '3) ' }),
      pageBlockSource('checklist', 'done', { checked: true }),
      pageBlockSource('quote', 'first\nsecond'),
      pageBlockSource('divider', ''),
      pageBlockSource('code', 'code', { marker: fence }),
      pageBlockSource('chart', 'plot', { marker: fence + 'chart' }),
      pageBlockSource('prompt', 'ask', { marker: fence + 'prompt' }),
      pageBlockSource('widget', 'card', { marker: fence + 'ui' })
    ]).toEqual([
      '### title',
      'text',
      '* item',
      '3) item',
      '- [x] done',
      '> first\n> second',
      '---',
      fence + '\ncode\n' + fence,
      fence + 'chart\nplot\n' + fence + 'chart',
      fence + 'prompt\nask\n' + fence + 'prompt',
      fence + 'ui\ncard\n' + fence + 'ui'
    ]);
  });

  it('strips inline emphasis, code, strike, and link markers into readable text', () => {
    const inline = '**bold** __bold__ *italic* _italic_ ~~strike~~ ' + '\x60code\x60' + ' [label](url) ![alt](img)';
    expect(pageBlockPlainText(inline)).toBe('bold bold italic italic strike code label alt');
  });
});
