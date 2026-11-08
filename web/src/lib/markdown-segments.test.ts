import { describe, expect, it } from 'vitest';
import { chartSegmentKey, messageCopyText, messageSourceText, splitMessageSegments } from './markdown-segments';

const chartA = '{"version":1,"type":"bar","title":"Revenue","x":{"key":"month"},"y":{"key":"revenue"},"data":{"values":[{"month":"Jan","revenue":1},{"month":"Feb","revenue":2}]}}';
const chartB = '{"version":1,"type":"line","title":"Trend","x":{"key":"day"},"y":{"key":"value"},"data":{"values":[{"day":"Mon","value":3}]}}';

function fence(raw: string, language = 'chart'): string {
  return `\`\`\`${language}\n${raw}\n\`\`\``;
}

describe('message segment splitter', () => {
  it('returns one text segment when there is no chart fence', () => {
    const source = '# Heading\n\nPlain prose.';
    expect(splitMessageSegments(source)).toEqual([{ kind: 'text', markdown: source }]);
  });

  it('finds a fence at the start and at the end', () => {
    const atStart = splitMessageSegments(`${fence(chartA)}\n\nAfter.`);
    expect(atStart[0]).toMatchObject({ kind: 'chart', index: 0, closed: true, raw: chartA });
    expect(atStart[1]).toEqual({ kind: 'text', markdown: 'After.' });

    const atEnd = splitMessageSegments(`Before.\n\n${fence(chartA)}`);
    expect(atEnd[0]).toEqual({ kind: 'text', markdown: 'Before.' });
    expect(atEnd[1]).toMatchObject({ kind: 'chart', index: 0, closed: true });
  });

  it('keeps two fences in order with prose between them', () => {
    const segments = splitMessageSegments(`First.\n\n${fence(chartA)}\n\nMiddle.\n\n${fence(chartB)}`);
    expect(segments.map(segment => segment.kind)).toEqual(['text', 'chart', 'text', 'chart']);
    expect(segments[0]).toEqual({ kind: 'text', markdown: 'First.' });
    expect(segments[2]).toEqual({ kind: 'text', markdown: 'Middle.' });
    expect(segments[3]).toMatchObject({ kind: 'chart', index: 1, raw: chartB });
  });

  it('marks an unclosed chart fence for a skeleton', () => {
    const segments = splitMessageSegments(`Intro.\n\n\`\`\`chart\n${chartA.slice(0, 40)}`);
    expect(segments).toHaveLength(2);
    expect(segments[1]).toMatchObject({ kind: 'chart', closed: false, index: 0 });
  });

  it('does not treat a chart fence inside a code block as a chart', () => {
    const source = `\`\`\`md\n${fence(chartA)}\n\`\`\``;
    const segments = splitMessageSegments(source);
    expect(segments).toHaveLength(1);
    expect(segments[0].kind).toBe('text');
    if (segments[0].kind === 'text') expect(segments[0].markdown).toContain('```chart');
  });

  it('normalizes CRLF inside a chart fence', () => {
    const source = `Prose.\r\n\r\n\`\`\`chart\r\n${chartA.replace(/\n/g, '\r\n')}\r\n\`\`\`\r\n\r\nAfter.`;
    const segments = splitMessageSegments(source);
    const chart = segments.find(segment => segment.kind === 'chart');
    expect(chart).toMatchObject({ kind: 'chart', closed: true });
    if (chart?.kind === 'chart') expect(chart.raw).not.toContain('\r');
  });

  it('splits a ui fence into a widget segment', () => {
    const segments = splitMessageSegments(`\`\`\`ui\n{"version":"1.0","createSurface":{"surfaceId":"s1"}}\n\`\`\``);
    expect(segments).toHaveLength(1);
    expect(segments[0]).toMatchObject({ kind: 'ui', index: 0, closed: true });
  });

  it('treats a four-backtick chart fence correctly', () => {
    const segments = splitMessageSegments(`\`\`\`\`chart\n${chartA}\n\`\`\`\``);
    expect(segments[0]).toMatchObject({ kind: 'chart', closed: true, raw: chartA });
  });
});

describe('chart copy behavior', () => {
  it('copies prose and chart summaries without JSON', () => {
    const source = `Intro.\n\n${fence(chartA)}\n\nOutro.`;
    const copy = messageCopyText(source);
    expect(copy).toContain('Intro.');
    expect(copy).toContain('Outro.');
    expect(copy).toContain('[chart: bar, "Revenue", 2 points]');
    expect(copy).not.toContain('"version"');
    expect(copy).not.toContain('revenue":1');
  });


  it('summarizes a query chart without copying its JSON', () => {
    const queryChart = JSON.stringify({
      version: 1,
      type: 'bar',
      title: 'Region revenue',
      x: { key: 'region' },
      y: { key: 'revenue' },
      series: [{ key: 'revenue', name: 'Revenue' }],
      data: { query: { version: 1, source: { attachment_id: 'attachment_1' }, group_by: ['region'], aggregate: [{ column: 'revenue', op: 'sum', as: 'revenue' }] } }
    });
    const copy = messageCopyText(`Prose.\n\n\`\`\`chart\n${queryChart}\n\`\`\``);
    expect(copy).toContain('[chart: bar, "Region revenue", computed from attachment_1]');
    expect(copy).not.toContain('"query"');
    expect(copy).not.toContain('"attachment_id"');
  });

  it('marks malformed and incomplete fences without leaking the payload', () => {
    expect(messageCopyText(fence('{"version":1}'))).toBe('[chart omitted]');
    expect(messageCopyText('```chart\n{"version":1}')).toBe('[chart: incomplete]');
  });

  it('keeps ordinary prose exactly as before', () => {
    expect(messageCopyText('  Plain **prose**.  ')).toBe('  Plain **prose**.  ');
  });


  it('summarizes widgets in copy and keeps widget payloads out of sources', () => {
    const ui = [
      '```ui',
      '{"version":"1.0","createSurface":{"surfaceId":"s1","catalogId":"eggui.native/1"}}',
      '{"version":"1.0","updateComponents":{"surfaceId":"s1","components":[{"id":"root","component":"Text","text":"Hello"}]}}',
      '```'
    ].join('\n');
    const source = `Intro.\n\n${ui}\n\nOutro.`;
    const copy = messageCopyText(source);
    expect(copy).toContain('[interactive widget: 1 component]');
    expect(copy).not.toContain('"createSurface"');
    const scanned = messageSourceText(source);
    expect(scanned).not.toContain('"createSurface"');
    expect(scanned).toContain('Outro.');
  });

  it('keeps chart payloads out of citation scanning', () => {
    const source = `Prose [source:src_fixture_1].\n\n${fence(chartA)}\n\nAfter.`;
    const scanned = messageSourceText(source);
    expect(scanned).toContain('Prose [source:src_fixture_1].');
    expect(scanned).toContain('After.');
    expect(scanned).not.toContain('"version"');
    expect(scanned).not.toContain('"revenue"');
  });

  it('builds a stable key from message, index and the payload hash', () => {
    const first = chartSegmentKey('message-1', 0, chartA);
    const second = chartSegmentKey('message-1', 0, chartA);
    const changed = chartSegmentKey('message-1', 0, `${chartA} `);
    expect(first).toBe(second);
    expect(first).not.toBe(changed);
    expect(first).toMatch(/^message-1:0:[0-9a-f]{64}$/);
  });
});
