import { describe, expect, it } from 'vitest';
import {
  CHART_TYPES,
  MAX_CHART_BYTES,
  buildChartModel,
  chartAriaLabel,
  chartSummary,
  chartTable,
  chartTsv,
  formatChartAxisNumber,
  formatChartDate,
  formatChartNumber,
  parseChartSpec
} from './chart-spec';

type Fixture = Record<string, unknown>;

function base(overrides: Fixture = {}): Fixture {
  return {
    version: 1,
    type: 'bar',
    title: 'Revenue by month',
    x: { key: 'month', label: 'Month' },
    y: { key: 'revenue', label: 'Revenue', format: 'currency' },
    data: {
      values: [
        { month: 'Jan', revenue: 120_000 },
        { month: 'Feb', revenue: 90_000 }
      ]
    },
    ...overrides
  };
}

function parse(value: unknown) {
  return parseChartSpec(JSON.stringify(value));
}

function expectFailure(value: unknown, code: string) {
  const result = parse(value);
  expect(result.ok).toBe(false);
  if (!result.ok) expect(result.error.code).toBe(code);
  return result;
}

function expectRawFailure(raw: string, code: string) {
  const result = parseChartSpec(raw);
  expect(result.ok).toBe(false);
  if (!result.ok) expect(result.error.code).toBe(code);
  return result;
}

describe('chart spec parser', () => {
  it.each(CHART_TYPES)('accepts a valid %s spec', type => {
    const values = type === 'scatter'
      ? [{ month: 1, revenue: 10 }, { month: 2, revenue: 20 }]
      : [{ month: 'Jan', revenue: 10 }, { month: 'Feb', revenue: 20 }];
    const result = parse(base({
      type,
      x: { key: 'month', label: 'Month', ...(type === 'scatter' ? { type: 'number' } : {}) },
      data: { values }
    }));
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.spec.type).toBe(type);
      expect(result.spec.rowCount).toBe(2);
      expect(result.summary).toContain(`[chart: ${type}`);
    }
  });

  it('requires a title', () => {
    expectFailure(base({ title: undefined }), 'missing-title');
    expectFailure(base({ title: '   ' }), 'missing-title');
  });

  it('rejects a title over 200 characters', () => {
    expectFailure(base({ title: 'x'.repeat(201) }), 'invalid-title');
  });

  it('rejects unknown and reserved chart types with distinct messages', () => {
    const unknown = expectFailure(base({ type: 'radar' }), 'unsupported-type');
    if (!unknown.ok) expect(unknown.error.message).toContain('Unknown chart type');
    const reserved = expectFailure(base({ type: 'heatmap' }), 'reserved-type');
    if (!reserved.ok) expect(reserved.error.message).toContain('not yet supported');
  });

  it('rejects non-object rows and nested values', () => {
    expectFailure(base({ data: { values: ['not-a-row'] } }), 'invalid-row');
    expectFailure(base({ data: { values: [{ month: 'Jan', revenue: 1, meta: { a: 1 } }] } }), 'invalid-row');
    expectFailure(base({ data: { values: [{ month: 'Jan', revenue: [1] }] } }), 'invalid-row');
  });

  it('rejects a row missing a referenced key', () => {
    const result = expectFailure(base({ data: { values: [{ month: 'Jan' }] } }), 'missing-key');
    if (!result.ok) expect(result.error.message).toContain('revenue');
  });

  it('rejects more than 2,000 rows', () => {
    const values = Array.from({ length: 2_001 }, (_, index) => ({ month: `M${index}`, revenue: index }));
    expectFailure(base({ data: { values } }), 'rows-range');
  });

  it('rejects more than 8 series', () => {
    const series = Array.from({ length: 9 }, (_, index) => ({ key: `s${index}` }));
    expectFailure(base({ series, y: undefined }), 'series-range');
  });

  it('rejects a payload over 64 KiB', () => {
    const raw = JSON.stringify(base()) + ' '.repeat(MAX_CHART_BYTES + 2);
    expectRawFailure(raw, 'payload-too-large');
  });

  it('rejects duplicate JSON keys', () => {
    const raw = '{"version":1,"type":"bar","title":"A","title":"B","x":{"key":"x"},"y":{"key":"v"},"data":{"values":[{"x":"a","v":1}]}}';
    expectRawFailure(raw, 'duplicate-key');
  });

  it('rejects NaN, Infinity and overflowing numbers', () => {
    const prefix = '{"version":1,"type":"bar","title":"A","x":{"key":"x"},"y":{"key":"v"},"data":{"values":[{"x":"a","v":';
    expectRawFailure(`${prefix}NaN}]}}`, 'non-finite');
    expectRawFailure(`${prefix}Infinity}]}}`, 'non-finite');
    expectRawFailure(`${prefix}1e999}]}}`, 'non-finite');
  });

  it('keeps HTML-like strings as data', () => {
    const result = parse(base({ title: '<img src=x onerror=alert(1)>' }));
    expect(result.ok).toBe(true);
    if (result.ok) expect(result.spec.title).toBe('<img src=x onerror=alert(1)>');
  });

  it('accepts negative values and a single row', () => {
    const negative = parse(base({ data: { values: [{ month: 'Jan', revenue: -10 }, { month: 'Feb', revenue: -4 }] } }));
    expect(negative.ok).toBe(true);
    const single = parse(base({ data: { values: [{ month: 'Jan', revenue: 7 }] } }));
    expect(single.ok).toBe(true);
    if (single.ok) {
      expect(single.spec.rowCount).toBe(1);
      expect(single.summary).toBe('[chart: bar, "Revenue by month", 1 point]');
    }
  });

  it('accepts data.query as the alternative to data.values', () => {
    const result = parse(base({
      data: { query: { version: 1, source: { attachment_id: 'attachment_1' }, group_by: ['month'], aggregate: [{ column: 'revenue', op: 'sum' }] } }
    }));
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.spec.dataSource).toBe('query');
      expect(result.spec.query?.source.attachment_id).toBe('attachment_1');
      expect(result.spec.rows).toEqual([]);
      expect(result.summary).toContain('computed from attachment_1');
    }
  });

  it('rejects invalid queries and mixed values/query data', () => {
    expectFailure(base({ data: {} }), 'missing-data');
    expectFailure(base({ data: { query: { group_by: 'month' } } }), 'invalid-query');
    expectFailure(base({
      data: {
        values: [{ month: 'Jan', revenue: 1 }],
        query: { version: 1, source: { attachment_id: 'attachment_1' } }
      }
    }), 'conflicting-data');
  });

  it('rejects non-numeric values for numeric encodings', () => {
    expectFailure(base({ data: { values: [{ month: 'Jan', revenue: '12' }] } }), 'invalid-value');
  });

  it('warns about unknown top-level fields and options', () => {
    const result = parse(base({ surprise: true, options: { stacked: true, mystery: 1 } }));
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.warnings.join(' ')).toContain('Unknown field "surprise"');
      expect(result.warnings.join(' ')).toContain('Unknown option "mystery"');
      expect(result.spec.options.stacked).toBe(true);
      expect(result.spec.options.legend).toBe(true);
    }
  });

  it('rejects a second pie series and negative pie values', () => {
    expectFailure(base({
      type: 'pie',
      series: [{ key: 'revenue' }, { key: 'other' }],
      data: { values: [{ month: 'Jan', revenue: 1, other: 2 }] }
    }), 'invalid-series');
    expectFailure(base({ type: 'pie', data: { values: [{ month: 'Jan', revenue: -1 }] } }), 'invalid-value');
  });

  it('accepts time axes and warns about an invalid date at render time', () => {
    const result = parse(base({
      x: { key: 'month', label: 'Month', type: 'time' },
      data: { values: [{ month: '2026-01-05', revenue: 1 }, { month: 'not-a-date', revenue: 2 }] }
    }));
    expect(result.ok).toBe(true);
    if (result.ok) {
      const model = buildChartModel(result.spec, 'en-US');
      expect(model.categories[0].label).toBe('Jan 5, 2026');
      expect(model.warnings.join(' ')).toContain('not a valid date');
    }
  });
});

describe('chart summary, table and formatting', () => {
  it('builds a compact summary', () => {
    const result = parse(base());
    expect(result.ok).toBe(true);
    if (result.ok) expect(chartSummary(result.spec)).toBe('[chart: bar, "Revenue by month", 2 points]');
  });

  it('formats numbers, currency, percent and dates with the given locale', () => {
    expect(formatChartNumber(1234.5, 'currency', 'en-US')).toBe('$1,234.50');
    expect(formatChartNumber(0.256, 'percent', 'en-US')).toBe('25.6%');
    expect(formatChartNumber(1_250_000, 'compact', 'en-US')).toBe('1.3M');
    expect(formatChartNumber(12.345, 'number', 'en-US')).toBe('12.35');
    expect(formatChartAxisNumber(120_000, 'currency', 'en-US', 'USD')).toBe('$120K');
    const date = formatChartDate('2026-01-05', 'en-US');
    expect(date.text).toBe('Jan 5, 2026');
    expect(date.warning).toBeNull();
    const invalid = formatChartDate('someday', 'en-US');
    expect(invalid.text).toBe('someday');
    expect(invalid.warning).toContain('not a valid date');
  });

  it('builds a data table with a 200-row cap and full TSV', () => {
    const values = Array.from({ length: 300 }, (_, index) => ({ month: `M${index}`, revenue: index }));
    const result = parse(base({ data: { values } }));
    expect(result.ok).toBe(true);
    if (!result.ok) return;

    const table = chartTable(result.spec, 200, 'en-US');
    expect(table.headers).toEqual(['Month', 'Revenue']);
    expect(table.rows).toHaveLength(200);
    expect(table.truncated).toBe(true);
    expect(table.caption).toContain('first 200');
    expect(table.rows[0]).toEqual(['M0', '$0']);

    const tsv = chartTsv(result.spec);
    expect(tsv.split('\n')).toHaveLength(301);
    expect(tsv.split('\n')[0]).toBe('Month\tRevenue');
    expect(tsv.split('\n')[1]).toBe('M0\t0');
  });

  it('summarizes type, series, point count and range for assistive tech', () => {
    const result = parse(base());
    expect(result.ok).toBe(true);
    if (!result.ok) return;
    const label = chartAriaLabel(result.spec, 'en-US');
    expect(label).toContain('Bar chart titled "Revenue by month"');
    expect(label).toContain('1 series, 2 points');
    expect(label).toContain('Values range from $90,000 to $120,000');
  });
});
