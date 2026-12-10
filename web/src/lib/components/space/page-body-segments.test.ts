import { describe, expect, it } from 'vitest';
import { splitPageBodySegments } from './page-body-segments';

const chart = '{"version":1,"type":"bar"}';
const fence = (info: string, raw: string) => '\x60\x60\x60' + info + '\n' + raw + '\n\x60\x60\x60';

describe('page body segments', () => {
  it('reports the line where a text segment starts after a chart fence', () => {
    const body = ['# Title', '', fence('chart', chart), '', '- [ ] Task after the chart'].join('\n');
    const segments = splitPageBodySegments(body);

    expect(segments.map(segment => segment.kind)).toEqual(['text', 'chart', 'text']);
    expect(segments[0].startLine).toBe(0);
    expect(segments[1].startLine).toBe(2);
    expect(segments[2].startLine).toBe(6);
    expect(segments[2].kind === 'text' && segments[2].markdown).toBe('- [ ] Task after the chart');
  });

  it('offsets the text after a prompt fence by the lines the prompt used', () => {
    const body = ['intro', '', fence('prompt', 'Ask about the page'), '', 'after the prompt'].join('\n');
    const segments = splitPageBodySegments(body);

    expect(segments.map(segment => segment.kind)).toEqual(['text', 'prompt', 'text']);
    expect(segments[0].startLine).toBe(0);
    expect(segments[1].startLine).toBe(2);
    expect(segments[2].startLine).toBe(6);
  });

  it('keeps a fence nested in another fence as ordinary text', () => {
    const nested = ['~~~~markdown', '\x60\x60\x60chart', chart, '\x60\x60\x60', '~~~~'].join('\n');
    const segments = splitPageBodySegments(nested);

    expect(segments.some(segment => segment.kind === 'chart')).toBe(false);
    expect(segments[0].startLine).toBe(0);
  });

  it('marks a chart fence that never closes', () => {
    const segments = splitPageBodySegments('text\n\x60\x60\x60chart\n{"version":1');

    const chartSegment = segments[1];
    expect(chartSegment.kind).toBe('chart');
    if (chartSegment.kind !== 'chart') throw new Error('expected a chart segment');
    expect(chartSegment.closed).toBe(false);
    expect(chartSegment.startLine).toBe(1);
  });
});
