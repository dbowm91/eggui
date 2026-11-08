import { describe, expect, it } from 'vitest';
import {
  DataQueryError,
  MAX_DATA_COLUMNS,
  MAX_INPUT_BYTES,
  MAX_QUERY_OPERATIONS,
  dataFormatForAttachment,
  parseDataQuery,
  parseTabularBytes,
  runDataQuery,
  type DataQuery,
  type ParsedTable
} from './transform';

const attachment = 'attachment_1';

function query(partial: Record<string, unknown> = {}): DataQuery {
  return parseDataQuery({
    version: 1,
    source: { attachment_id: attachment },
    ...partial
  });
}

const base: ParsedTable = {
  columns: ['date', 'region', 'revenue', 'units', 'profit'],
  rows: [
    { date: '2026-01-01', region: 'East', revenue: 10, units: 1, profit: 2 },
    { date: '2026-01-15', region: 'West', revenue: 20, units: 2, profit: 4 },
    { date: '2026-02-01', region: 'East', revenue: null, units: 0, profit: 0 }
  ],
  warnings: []
};

function run(partial: Record<string, unknown>, table = base) {
  return runDataQuery(table, query(partial));
}

function bytes(text: string): ArrayBuffer {
  return new TextEncoder().encode(text).buffer as ArrayBuffer;
}

describe('data query parser', () => {
  it('normalizes a complete query', () => {
    const parsed = query({
      select: ['month', 'revenue'],
      filter: [{ column: 'region', op: 'eq', value: 'West' }],
      derive: [{ as: 'margin', op: 'div', left: { column: 'profit' }, right: { column: 'revenue' } }],
      group_by: ['month'],
      aggregate: [{ column: 'revenue', op: 'sum', as: 'revenue' }],
      date_trunc: [{ column: 'date', unit: 'month', as: 'month' }],
      bin: [{ column: 'revenue', width: 10 }],
      sort: [{ column: 'month', dir: 'asc' }],
      limit: 100
    });
    expect(parsed.filter[0].op).toBe('eq');
    expect(parsed.derive[0].op).toBe('div');
    expect(parsed.date_trunc[0].as).toBe('month');
    expect(parsed.bin[0].as).toBe('revenue');
    expect(parsed.aggregate[0].as).toBe('revenue');
    expect(parsed.limit).toBe(100);
  });

  it('rejects unknown fields/ops, bad limits, oversized in lists and path traversal', () => {
    expect(() => query({ surprise: true })).toThrow(DataQueryError);
    expect(() => query({ filter: [{ column: 'region', op: 'like', value: 'East' }] })).toThrow(DataQueryError);
    expect(() => query({ limit: 501 })).toThrow(DataQueryError);
    expect(() => query({ filter: [{ column: 'region', op: 'in', value: Array.from({ length: 51 }, () => 'East') }] })).toThrow(DataQueryError);
    expect(() => parseDataQuery({ version: 1, source: { attachment_id: '../secret' } })).toThrow(DataQueryError);
    expect(() => query({ bin: [{ column: 'revenue', width: 0 }] })).toThrow(DataQueryError);
  });

  it('caps the number of operations at 20', () => {
    const filters = Array.from({ length: MAX_QUERY_OPERATIONS }, (_, index) => ({ column: 'region', op: 'eq', value: `R${index}` }));
    expect(() => query({ filter: filters })).not.toThrow();
    expect(() => query({ filter: [...filters, { column: 'region', op: 'eq', value: 'extra' }] })).toThrow(DataQueryError);
  });
});

describe('filters and derives', () => {
  it('supports every filter operator with type-aware comparisons', () => {
    expect(run({ filter: [{ column: 'region', op: 'eq', value: 'East' }] }).rows).toHaveLength(2);
    expect(run({ filter: [{ column: 'region', op: 'ne', value: 'West' }] }).rows).toHaveLength(2);
    expect(run({ filter: [{ column: 'revenue', op: 'gt', value: 10 }] }).rows).toHaveLength(1);
    expect(run({ filter: [{ column: 'revenue', op: 'gte', value: 10 }] }).rows).toHaveLength(2);
    expect(run({ filter: [{ column: 'revenue', op: 'lt', value: 20 }] }).rows).toHaveLength(1);
    expect(run({ filter: [{ column: 'revenue', op: 'lte', value: 20 }] }).rows).toHaveLength(2);
    expect(run({ filter: [{ column: 'region', op: 'in', value: ['East', 'West'] }] }).rows).toHaveLength(3);
    expect(run({ filter: [{ column: 'region', op: 'contains', value: 'as' }] }).rows).toHaveLength(2);
    expect(run({ filter: [{ column: 'revenue', op: 'is_null' }] }).rows).toHaveLength(1);
  });

  it('rejects type mismatches instead of coercing', () => {
    expect(() => run({ filter: [{ column: 'revenue', op: 'gt', value: '10' }] })).toThrow(DataQueryError);
    expect(() => run({ filter: [{ column: 'region', op: 'contains', value: 1 }] })).toThrow(DataQueryError);
  });

  it('supports every derive operation, literals and division by zero', () => {
    const table: ParsedTable = {
      columns: ['a', 'b'],
      rows: [{ a: 10, b: 2 }, { a: 10, b: 0 }, { a: null, b: 2 }],
      warnings: []
    };
    const add = run({ derive: [{ as: 'x', op: 'add', left: { column: 'a' }, right: { literal: 5 } }] }, table);
    expect(add.rows[0].x).toBe(15);
    const div = run({ derive: [{ as: 'x', op: 'div', left: { column: 'a' }, right: { column: 'b' } }] }, table);
    expect(div.rows[0].x).toBe(5);
    expect(div.rows[1].x).toBeNull();
    expect(div.rows[2].x).toBeNull();
    expect(run({ derive: [{ as: 'x', op: 'sub', left: { column: 'a' }, right: { column: 'b' } }] }, table).rows[0].x).toBe(8);
    expect(run({ derive: [{ as: 'x', op: 'mul', left: { column: 'a' }, right: { column: 'b' } }] }, table).rows[0].x).toBe(20);
  });
});

describe('date truncation, binning, grouping and sorting', () => {
  it('supports every date_trunc unit and warns on invalid dates', () => {
    const table: ParsedTable = {
      columns: ['date', 'value'],
      rows: [
        { date: '2026-01-15T13:45:00Z', value: 1 },
        { date: 'not-a-date', value: 2 }
      ],
      warnings: []
    };
    for (const unit of ['hour', 'day', 'week', 'month', 'year'] as const) {
      const result = run({ date_trunc: [{ column: 'date', unit }] }, table);
      expect(result.rows[0].date).not.toBeNull();
      expect(result.rows[1].date).toBeNull();
      expect(result.warnings.join(' ')).toContain('could not be parsed');
    }
  });

  it('supports binning with numeric widths', () => {
    const result = run({ bin: [{ column: 'revenue', width: 10 }] });
    expect(result.rows[0].revenue).toBe(10);
    expect(result.rows[1].revenue).toBe(20);
    expect(result.rows[2].revenue).toBeNull();
  });

  it('supports every aggregate and null handling', () => {
    const aggregate = run({ aggregate: [
      { column: 'revenue', op: 'sum', as: 'sum' },
      { column: 'revenue', op: 'mean', as: 'mean' },
      { column: 'revenue', op: 'median', as: 'median' },
      { column: 'revenue', op: 'min', as: 'min' },
      { column: 'revenue', op: 'max', as: 'max' },
      { column: 'revenue', op: 'count', as: 'count' },
      { column: 'units', op: 'count_distinct', as: 'distinct' }
    ] });
    expect(aggregate.rows).toHaveLength(1);
    expect(aggregate.rows[0]).toEqual({ sum: 30, mean: 15, median: 15, min: 10, max: 20, count: 2, distinct: 3 });
  });

  it('groups by a column and keeps group order stable', () => {
    const result = run({
      group_by: ['region'],
      aggregate: [{ column: 'revenue', op: 'sum', as: 'total' }],
      sort: [{ column: 'total', dir: 'desc' }]
    });
    expect(result.rows).toEqual([{ region: 'West', total: 20 }, { region: 'East', total: 10 }]);
  });

  it('sorts ascending/descending, is stable and puts nulls last', () => {
    const table: ParsedTable = {
      columns: ['id', 'value'],
      rows: [
        { id: 'a', value: 2 },
        { id: 'b', value: 1 },
        { id: 'c', value: 2 },
        { id: 'd', value: null }
      ],
      warnings: []
    };
    const asc = run({ sort: [{ column: 'value', dir: 'asc' }] }, table);
    expect(asc.rows.map(row => row.id)).toEqual(['b', 'a', 'c', 'd']);
    const desc = run({ sort: [{ column: 'value', dir: 'desc' }] }, table);
    expect(desc.rows.map(row => row.id)).toEqual(['a', 'c', 'b', 'd']);
    expect(() => run({ sort: [{ column: 'value', dir: 'asc' }] }, {
      columns: ['value'], rows: [{ value: 1 }, { value: 'x' }], warnings: []
    })).toThrow(DataQueryError);
  });

  it('applies select after grouping and limit last', () => {
    const result = run({
      group_by: ['region'],
      aggregate: [{ column: 'revenue', op: 'sum', as: 'total' }],
      select: ['region', 'total'],
      sort: [{ column: 'total', dir: 'desc' }],
      limit: 1
    });
    expect(result.rows).toEqual([{ region: 'West', total: 20 }]);
    expect(result.truncated).toBe(true);
    expect(result.row_count).toBe(1);
  });
});

describe('caps and truncation', () => {
  it('caps output at 500 rows and reports truncation', () => {
    const rows = Array.from({ length: 600 }, (_, index) => ({ value: index }));
    const result = run({ select: ['value'] }, { columns: ['value'], rows, warnings: [] });
    expect(result.rows).toHaveLength(500);
    expect(result.row_count).toBe(500);
    expect(result.truncated).toBe(true);
  });

  it('accepts 64 columns and rejects 65', () => {
    const columns = Array.from({ length: MAX_DATA_COLUMNS }, (_, index) => `c${index}`);
    const rows = [Object.fromEntries(columns.map((column, index) => [column, index]))];
    expect(run({ select: ['c0'] }, { columns, rows, warnings: [] }).rows).toHaveLength(1);
    expect(() => run({}, { columns: [...columns, 'extra'], rows, warnings: [] })).toThrow(DataQueryError);
  });

  it('rejects oversized input bytes', () => {
    expect(() => parseTabularBytes(new ArrayBuffer(MAX_INPUT_BYTES + 1), 'csv')).toThrow(DataQueryError);
  });
});

describe('CSV, TSV and JSON parsing', () => {
  it('parses CSV with BOM, CRLF, quoted newline and duplicate headers', () => {
    const parsed = parseTabularBytes(bytes('\uFEFFname,name,note\r\n"Ada",1,"first\nsecond"\r\nGrace,2,"=cmd|test"'), 'csv');
    expect(parsed.columns).toEqual(['name', 'name (2)', 'note']);
    expect(parsed.rows).toHaveLength(2);
    expect(parsed.rows[0].name).toBe('Ada');
    expect(parsed.rows[0]['name (2)']).toBe(1);
    expect(parsed.rows[0].note).toBe('first\nsecond');
    expect(parsed.rows[1].note).toBe('=cmd|test');
    const html = parseTabularBytes(bytes('<script>,value\n1,<img onerror=alert(1)>'), 'csv');
    expect(html.columns[0]).toBe('<script>');
    expect(html.rows[0].value).toBe('<img onerror=alert(1)>');
  });

  it('parses TSV and sniffs semicolon/pipe delimiters', () => {
    const tsv = parseTabularBytes(bytes('region\trevenue\nEast\t10\n'), 'tsv');
    expect(tsv.columns).toEqual(['region', 'revenue']);
    expect(tsv.rows[0]).toEqual({ region: 'East', revenue: 10 });
    const semicolon = parseTabularBytes(bytes('region;revenue\nWest;20'), 'csv');
    expect(semicolon.rows[0]).toEqual({ region: 'West', revenue: 20 });
    const pipe = parseTabularBytes(bytes('region|revenue\nNorth|30'), 'csv');
    expect(pipe.rows[0]).toEqual({ region: 'North', revenue: 30 });
  });

  it('handles empty and malformed text safely', () => {
    const empty = parseTabularBytes(bytes(''), 'csv');
    expect(empty.columns).toEqual([]);
    expect(empty.rows).toEqual([]);
    expect(() => parseTabularBytes(new Uint8Array([0xff, 0xfe, 0xfd]).buffer, 'csv')).toThrow(DataQueryError);
  });

  it('parses JSON arrays, single array properties and one-level flattening', () => {
    const array = parseTabularBytes(bytes(JSON.stringify([{ region: 'East', revenue: 10 }, { region: 'West', revenue: 20 }])), 'json');
    expect(array.columns).toEqual(['region', 'revenue']);
    expect(array.rows).toHaveLength(2);
    const object = parseTabularBytes(bytes(JSON.stringify({ data: [{ region: 'East', metrics: { revenue: 10 } }] })), 'json');
    expect(object.columns).toEqual(['region', 'metrics.revenue']);
    expect(object.rows[0]['metrics.revenue']).toBe(10);
    expect(() => parseTabularBytes(bytes(JSON.stringify({ object: { a: 1 } })), 'json')).toThrow(DataQueryError);
    expect(() => parseTabularBytes(bytes(JSON.stringify([{ a: { b: { c: 1 } } }])), 'json')).toThrow(DataQueryError);
  });

  it('keeps hostile strings as data and prototype keys safe', () => {
    const raw = '[{"script":"<script>alert(1)</script>","__proto__":{"polluted":true},"constructor":"x","huge":1e308}]';
    const parsed = parseTabularBytes(bytes(raw), 'json');
    expect(parsed.rows[0].script).toBe('<script>alert(1)</script>');
    expect(parsed.rows[0].huge).toBe(1e308);
    expect(({} as { polluted?: boolean }).polluted).toBeUndefined();
    expect(parsed.rows[0]['__proto__.polluted']).toBe(true);
  });

  it('detects attachment format from the filename', () => {
    expect(dataFormatForAttachment('sales.csv')).toBe('csv');
    expect(dataFormatForAttachment('sales.tsv')).toBe('tsv');
    expect(dataFormatForAttachment('sales.json')).toBe('json');
    expect(dataFormatForAttachment('sales.txt')).toBe('csv');
    expect(dataFormatForAttachment('data', 'application/json')).toBe('json');
  });

  it('computes a 10,000-row CSV in under 500ms', () => {
    const rows = Array.from({ length: 10_000 }, (_, index) => `${index % 2 ? 'East' : 'West'},${index}`);
    const csv = `region,revenue\n${rows.join('\n')}`;
    const started = performance.now();
    const parsed = parseTabularBytes(bytes(csv), 'csv');
    const result = runDataQuery(parsed, query({
      group_by: ['region'],
      aggregate: [{ column: 'revenue', op: 'sum', as: 'revenue' }]
    }));
    const elapsed = performance.now() - started;
    expect(result.rows).toHaveLength(2);
    expect(result.rows.find(row => row.region === 'East')?.revenue).toBe(25_000_000);
    expect(elapsed).toBeLessThan(500);
  });
});
