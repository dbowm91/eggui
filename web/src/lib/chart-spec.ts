/**
 * Tier 1 chart descriptor: strict parser, formatter, summary and data-table helpers.
 *
 * The descriptor is model-authored, untrusted JSON. Nothing in this module
 * produces HTML; every string is returned as plain data and rendered by Svelte.
 */

import { validateDataQuery, type DataQuery } from './data/transform';

export const CHART_VERSION = 1;
export const MAX_CHART_BYTES = 64 * 1024;
export const MAX_CHART_ROWS = 2_000;
export const MAX_CHART_SERIES = 8;
export const MAX_CHART_TITLE_CHARS = 200;
export const MAX_CHART_SUBTITLE_CHARS = 300;
export const MAX_CHART_DISPLAY_ROWS = 200;
export const MAX_CHART_SEGMENTS = 4;
export const MAX_PIE_SLICES = 12;
export const MAX_SCATTER_POINTS = 2_000;

export const CHART_TYPES = ['bar', 'line', 'area', 'scatter', 'pie', 'donut'] as const;
export type ChartType = (typeof CHART_TYPES)[number];

export const RESERVED_CHART_TYPES = ['heatmap', 'treemap', 'sankey', 'graph', 'geo', '3d'] as const;

export const CHART_VALUE_FORMATS = ['number', 'compact', 'currency', 'percent', 'date'] as const;
export type ChartValueFormat = (typeof CHART_VALUE_FORMATS)[number];

export type ChartScalar = string | number | boolean | null;
export type ChartRow = Record<string, ChartScalar>;

export type ChartAttachment = {
  id?: string;
  attachment_id?: string;
  name?: string;
  media_type?: string;
  bytes?: number;
};

export type ChartAxisType = 'category' | 'time' | 'number';

export type ChartAxisSpec = {
  key: string;
  label: string;
  type: ChartAxisType;
  format: ChartValueFormat | null;
};

export type ChartSeriesSpec = {
  key: string;
  name: string;
  format: ChartValueFormat | null;
};

export type ChartOptions = {
  stacked: boolean;
  horizontal: boolean;
  legend: boolean;
  beginAtZero: boolean;
  currency: string;
};

export type ChartSpec = {
  version: typeof CHART_VERSION;
  type: ChartType;
  title: string;
  subtitle: string | null;
  x: ChartAxisSpec;
  yLabel: string;
  series: ChartSeriesSpec[];
  rows: ChartRow[];
  rowCount: number;
  options: ChartOptions;
  query: DataQuery | null;
  dataSource: 'values' | 'query';
};

export type ChartErrorCode =
  | 'payload-too-large'
  | 'invalid-json'
  | 'non-finite'
  | 'duplicate-key'
  | 'invalid-shape'
  | 'invalid-version'
  | 'unsupported-type'
  | 'reserved-type'
  | 'missing-title'
  | 'invalid-title'
  | 'missing-data'
  | 'data-query-disabled'
  | 'conflicting-data'
  | 'invalid-query'
  | 'rows-range'
  | 'invalid-row'
  | 'series-range'
  | 'invalid-series'
  | 'missing-key'
  | 'invalid-value'
  | 'invalid-axis'
  | 'invalid-option';

export type ChartSpecError = {
  code: ChartErrorCode;
  message: string;
};

export type ChartParseSuccess = {
  ok: true;
  spec: ChartSpec;
  warnings: string[];
  summary: string;
};

export type ChartParseFailure = {
  ok: false;
  error: ChartSpecError;
  warnings: string[];
};

export type ChartParseResult = ChartParseSuccess | ChartParseFailure;

export type ChartCategory = {
  label: string;
  raw: ChartScalar;
  numeric: number | null;
  dateMs: number | null;
};

export type ChartSeriesData = {
  key: string;
  name: string;
  format: ChartValueFormat | null;
  values: Array<number | null>;
};

export type ChartModel = {
  categories: ChartCategory[];
  series: ChartSeriesData[];
  warnings: string[];
  hasValues: boolean;
  yMin: number;
  yMax: number;
};

export type ChartTable = {
  caption: string;
  headers: string[];
  rows: string[][];
  truncated: boolean;
  total: number;
};

export const CHART_TYPE_LABELS: Record<ChartType, string> = {
  bar: 'Bar',
  line: 'Line',
  area: 'Area',
  scatter: 'Scatter',
  pie: 'Pie',
  donut: 'Donut'
};

const KNOWN_TOP_LEVEL_KEYS = new Set([
  'version',
  'type',
  'title',
  'subtitle',
  'x',
  'y',
  'series',
  'data',
  'options'
]);

const KNOWN_OPTION_KEYS = new Set(['stacked', 'horizontal', 'legend', 'beginAtZero', 'currency']);

function asRecord(value: unknown): Record<string, unknown> | null {
  return value !== null && typeof value === 'object' && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

function isScalar(value: unknown): value is ChartScalar {
  return (
    value === null ||
    typeof value === 'string' ||
    typeof value === 'boolean' ||
    (typeof value === 'number' && Number.isFinite(value))
  );
}

function byteLength(value: string): number {
  return new TextEncoder().encode(value).byteLength;
}

function charLength(value: string): number {
  return Array.from(value).length;
}

function trimTo(value: string, limit: number): string {
  const chars = Array.from(value.trim());
  return chars.length > limit ? chars.slice(0, limit).join('') : chars.join('');
}

function describe(value: unknown): string {
  const text = typeof value === 'string' ? value : JSON.stringify(value);
  if (!text) return 'value';
  return text.length > 40 ? `${text.slice(0, 40)}…` : text;
}

function failure(code: ChartErrorCode, message: string, warnings: string[] = []): ChartParseFailure {
  return { ok: false, error: { code, message }, warnings };
}

/** Scan JSON text without building values to find a key repeated in one object. */
export function findDuplicateJsonKey(raw: string): string | null {
  type Frame = { kind: 'object' | 'array'; keys: Set<string>; expectKey: boolean };
  const stack: Frame[] = [];
  let index = 0;

  while (index < raw.length) {
    const char = raw[index];

    if (char === '"') {
      const start = index;
      index += 1;
      while (index < raw.length) {
        const current = raw[index];
        if (current === '\\') {
          index += 2;
          continue;
        }
        if (current === '"') {
          index += 1;
          break;
        }
        index += 1;
      }
      const frame = stack[stack.length - 1];
      if (frame && frame.kind === 'object' && frame.expectKey) {
        let key = raw.slice(start + 1, Math.max(start + 1, index - 1));
        try {
          key = JSON.parse(raw.slice(start, index)) as string;
        } catch {
          // Keep the raw text; JSON.parse will report the syntax failure.
        }
        if (frame.keys.has(key)) return key;
        frame.keys.add(key);
        frame.expectKey = false;
      }
      continue;
    }

    if (char === '{') {
      stack.push({ kind: 'object', keys: new Set(), expectKey: true });
      index += 1;
      continue;
    }
    if (char === '[') {
      stack.push({ kind: 'array', keys: new Set(), expectKey: false });
      index += 1;
      continue;
    }
    if (char === '}' || char === ']') {
      stack.pop();
      index += 1;
      continue;
    }
    if (char === ',') {
      const frame = stack[stack.length - 1];
      if (frame) frame.expectKey = frame.kind === 'object';
      index += 1;
      continue;
    }
    if (char === ':' || /\s/.test(char)) {
      index += 1;
      continue;
    }

    const frame = stack[stack.length - 1];
    if (frame) frame.expectKey = false;
    const start = index;
    while (index < raw.length && !/[\s,\]}"']/.test(raw[index])) index += 1;
    if (index === start) index += 1;
  }

  return null;
}

/** Detect `NaN` / `Infinity` tokens outside JSON strings. */
export function hasNonFiniteLiteral(raw: string): boolean {
  let index = 0;
  while (index < raw.length) {
    const char = raw[index];
    if (char === '"') {
      index += 1;
      while (index < raw.length) {
        if (raw[index] === '\\') {
          index += 2;
          continue;
        }
        if (raw[index] === '"') {
          index += 1;
          break;
        }
        index += 1;
      }
      continue;
    }
    const nonFinite = raw.startsWith('NaN', index)
      || raw.startsWith('Infinity', index)
      || raw.startsWith('+Infinity', index)
      || raw.startsWith('-Infinity', index);
    if (nonFinite) return true;
    index += 1;
  }
  return false;
}

function containsNonFiniteNumber(value: unknown): boolean {
  const stack: unknown[] = [value];
  while (stack.length) {
    const item = stack.pop();
    if (typeof item === 'number') {
      if (!Number.isFinite(item)) return true;
      continue;
    }
    if (Array.isArray(item)) {
      for (const child of item) stack.push(child);
      continue;
    }
    if (item && typeof item === 'object') {
      for (const child of Object.values(item as Record<string, unknown>)) stack.push(child);
    }
  }
  return false;
}

function resolveAxisType(raw: Record<string, unknown>, type: ChartType, warnings: string[]): ChartAxisType {
  const requested = raw.type;
  const format = typeof raw.format === 'string' ? raw.format : '';
  if (requested === undefined || requested === 'auto') {
    if (type === 'scatter') return 'number';
    if (format === 'date') return 'time';
    return 'category';
  }
  if (requested === 'category' || requested === 'time' || requested === 'number') return requested;
  warnings.push(`Unknown x-axis type "${describe(requested)}" was treated as a category axis.`);
  return 'category';
}

function readFormat(value: unknown, field: string, warnings: string[]): ChartValueFormat | null {
  if (value === undefined) return null;
  if (typeof value === 'string' && (CHART_VALUE_FORMATS as readonly string[]).includes(value)) {
    return value as ChartValueFormat;
  }
  warnings.push(`Unknown ${field} format "${describe(value)}" was ignored.`);
  return null;
}

function readBooleanOption(value: unknown, field: string): boolean | ChartSpecError {
  if (value === undefined) return false;
  if (typeof value === 'boolean') return value;
  return { code: 'invalid-option', message: `options.${field} must be a boolean.` };
}

function readOptions(value: unknown, type: ChartType, warnings: string[]): ChartOptions | ChartSpecError {
  const options: ChartOptions = {
    stacked: false,
    horizontal: false,
    legend: true,
    beginAtZero: type === 'bar' || type === 'area',
    currency: 'USD'
  };
  if (value === undefined) return options;
  const raw = asRecord(value);
  if (!raw) return { code: 'invalid-option', message: 'options must be an object.' };

  for (const key of Object.keys(raw)) {
    if (!KNOWN_OPTION_KEYS.has(key)) warnings.push(`Unknown option "${describe(key)}" was ignored.`);
  }

  const stacked = readBooleanOption(raw.stacked, 'stacked');
  if (typeof stacked !== 'boolean') return stacked;
  const horizontal = readBooleanOption(raw.horizontal, 'horizontal');
  if (typeof horizontal !== 'boolean') return horizontal;
  const legend = raw.legend === undefined ? true : readBooleanOption(raw.legend, 'legend');
  if (typeof legend !== 'boolean') return legend;
  const beginAtZero = raw.beginAtZero === undefined ? options.beginAtZero : readBooleanOption(raw.beginAtZero, 'beginAtZero');
  if (typeof beginAtZero !== 'boolean') return beginAtZero;

  if (stacked && type !== 'bar' && type !== 'area') {
    warnings.push(`Stacking is not available for ${type} charts.`);
  } else {
    options.stacked = stacked;
  }
  if (horizontal && type !== 'bar') {
    warnings.push(`Horizontal layout is not available for ${type} charts.`);
  } else {
    options.horizontal = horizontal;
  }
  options.legend = legend;
  options.beginAtZero = beginAtZero;

  if (raw.currency !== undefined) {
    if (typeof raw.currency === 'string' && /^[A-Za-z]{3}$/.test(raw.currency.trim())) {
      options.currency = raw.currency.trim().toUpperCase();
    } else {
      warnings.push('options.currency must be a three-letter currency code; USD was used.');
    }
  }

  return options;
}

function readSeries(
  raw: Record<string, unknown>,
  y: Record<string, unknown> | null,
  type: ChartType,
  warnings: string[]
): ChartSeriesSpec[] | ChartSpecError {
  const yFormat = y ? readFormat(y.format, 'y-axis', warnings) : null;
  const yLabel = y && typeof y.label === 'string' ? trimTo(y.label, MAX_CHART_TITLE_CHARS) : '';

  if (raw.series === undefined) {
    if (!y) return { code: 'invalid-series', message: 'A chart needs a "series" array or a "y" object with a key.' };
    const key = typeof y.key === 'string' ? y.key.trim() : '';
    if (!key) return { code: 'invalid-series', message: 'y.key must be a non-empty string.' };
    return [{ key, name: yLabel || key, format: yFormat }];
  }

  if (!Array.isArray(raw.series)) return { code: 'invalid-series', message: 'series must be an array.' };
  if (raw.series.length < 1 || raw.series.length > MAX_CHART_SERIES) {
    return {
      code: 'series-range',
      message: `A chart needs between 1 and ${MAX_CHART_SERIES} series.`
    };
  }

  const series: ChartSeriesSpec[] = [];
  const seen = new Set<string>();
  for (const entry of raw.series) {
    const item = asRecord(entry);
    if (!item) return { code: 'invalid-series', message: 'Every series entry must be an object.' };
    const key = typeof item.key === 'string' ? item.key.trim() : '';
    if (!key) return { code: 'invalid-series', message: 'Every series entry needs a non-empty "key".' };
    if (seen.has(key)) return { code: 'invalid-series', message: `Series "${key}" is listed more than once.` };
    seen.add(key);
    const name = typeof item.name === 'string' ? trimTo(item.name, MAX_CHART_TITLE_CHARS) : '';
    series.push({
      key,
      name: name || (raw.series.length === 1 && yLabel ? yLabel : key),
      format: item.format === undefined ? yFormat : readFormat(item.format, `series "${key}"`, warnings)
    });
  }

  if (type === 'pie' || type === 'donut') {
    if (series.length !== 1) {
      return { code: 'invalid-series', message: 'Pie and donut charts support one value series.' };
    }
  }

  if (y && typeof y.key === 'string' && y.key.trim() && !seen.has(y.key.trim())) {
    warnings.push('y.key is ignored when series is present.');
  }

  return series;
}

/**
 * Parse one chart fence payload. The result is a discriminated union so callers
 * must handle the error branch; the parser never throws on untrusted input.
 */
export function parseChartSpec(raw: string): ChartParseResult {
  const warnings: string[] = [];

  if (byteLength(raw) > MAX_CHART_BYTES) {
    return failure(
      'payload-too-large',
      `Chart specs are limited to ${Math.floor(MAX_CHART_BYTES / 1024)} KiB.`
    );
  }

  if (hasNonFiniteLiteral(raw)) {
    return failure('non-finite', 'Numbers must be finite; NaN and Infinity are not allowed.');
  }

  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch (cause) {
    const message = cause instanceof Error ? cause.message : 'invalid JSON';
    return failure('invalid-json', `The chart spec is not valid JSON: ${message}`);
  }

  if (containsNonFiniteNumber(parsed)) {
    return failure('non-finite', 'Numbers must be finite; NaN and Infinity are not allowed.');
  }

  const duplicate = findDuplicateJsonKey(raw);
  if (duplicate !== null) {
    return failure('duplicate-key', `The chart spec repeats the key "${duplicate}".`);
  }

  const root = asRecord(parsed);
  if (!root) return failure('invalid-shape', 'A chart spec must be one JSON object.');

  for (const key of Object.keys(root)) {
    if (!KNOWN_TOP_LEVEL_KEYS.has(key)) warnings.push(`Unknown field "${describe(key)}" was ignored.`);
  }

  if (root.version !== CHART_VERSION) {
    return failure('invalid-version', `Chart spec version must be ${CHART_VERSION}.`, warnings);
  }

  if (typeof root.type !== 'string' || !root.type.trim()) {
    return failure('invalid-shape', 'A chart spec needs a "type".', warnings);
  }
  const requestedType = root.type.trim().toLowerCase();
  if ((RESERVED_CHART_TYPES as readonly string[]).includes(requestedType)) {
    return failure('reserved-type', `"${requestedType}" charts are not yet supported.`, warnings);
  }
  if (!(CHART_TYPES as readonly string[]).includes(requestedType)) {
    return failure('unsupported-type', `Unknown chart type "${describe(requestedType)}".`, warnings);
  }
  const type = requestedType as ChartType;

  if (typeof root.title !== 'string') {
    return failure('missing-title', 'A chart spec needs a title (1-200 characters).', warnings);
  }
  const title = root.title.trim();
  if (!title) return failure('missing-title', 'A chart spec needs a title (1-200 characters).', warnings);
  if (charLength(title) > MAX_CHART_TITLE_CHARS) {
    return failure('invalid-title', `Chart titles are limited to ${MAX_CHART_TITLE_CHARS} characters.`, warnings);
  }

  let subtitle: string | null = null;
  if (root.subtitle !== undefined) {
    if (typeof root.subtitle !== 'string') {
      warnings.push('The chart subtitle was ignored because it is not a string.');
    } else {
      subtitle = trimTo(root.subtitle, MAX_CHART_SUBTITLE_CHARS) || null;
      if (charLength(root.subtitle.trim()) > MAX_CHART_SUBTITLE_CHARS) {
        warnings.push(`The chart subtitle was shortened to ${MAX_CHART_SUBTITLE_CHARS} characters.`);
      }
    }
  }

  const data = asRecord(root.data);
  if (!data) return failure('missing-data', 'A chart spec needs a "data" object with values or a query.', warnings);
  const hasValues = data.values !== undefined;
  const hasQuery = data.query !== undefined;
  if (hasValues && hasQuery) {
    return failure('conflicting-data', 'Use either data.values or data.query, not both.', warnings);
  }
  if (!hasValues && !hasQuery) {
    return failure('missing-data', 'A chart spec needs data.values or data.query.', warnings);
  }

  let query: DataQuery | null = null;
  if (hasQuery) {
    const validated = validateDataQuery(data.query);
    if (!validated.ok) return failure('invalid-query', validated.error, warnings);
    query = validated.query;
  }

  const rows: ChartRow[] = [];
  if (hasValues) {
    if (!Array.isArray(data.values)) {
      return failure('missing-data', 'A chart spec needs data.values with inline rows.', warnings);
    }
    if (data.values.length < 1 || data.values.length > MAX_CHART_ROWS) {
      return failure(
        'rows-range',
        `A chart needs between 1 and ${MAX_CHART_ROWS.toLocaleString('en-US')} rows.`,
        warnings
      );
    }
    for (let index = 0; index < data.values.length; index += 1) {
      const candidate = asRecord(data.values[index]);
      if (!candidate) {
        return failure('invalid-row', `Row ${index + 1} must be an object of scalar values.`, warnings);
      }
      const row: ChartRow = {};
      for (const [key, value] of Object.entries(candidate)) {
        if (!isScalar(value)) {
          return failure('invalid-row', `Row ${index + 1} field "${key}" must be a string, number, boolean, or null.`, warnings);
        }
        row[key] = value;
      }
      rows.push(row);
    }
  }

  const x = asRecord(root.x);
  if (!x) return failure('invalid-axis', 'A chart spec needs an "x" object with a "key".', warnings);
  const xKey = typeof x.key === 'string' ? x.key.trim() : '';
  if (!xKey) return failure('invalid-axis', 'x.key must be a non-empty string.', warnings);
  const xType = resolveAxisType(x, type, warnings);
  const xFormat = readFormat(x.format, 'x-axis', warnings);
  const xLabel = typeof x.label === 'string' && x.label.trim()
    ? trimTo(x.label, MAX_CHART_TITLE_CHARS)
    : xKey;

  const y = root.y === undefined ? null : asRecord(root.y);
  if (root.y !== undefined && !y) {
    return failure('invalid-axis', 'y must be an object with a "key".', warnings);
  }
  const series = readSeries(root, y, type, warnings);
  if ('code' in series) return failure(series.code, series.message, warnings);

  const referenced = new Set<string>([xKey, ...series.map(item => item.key)]);
  if (!query) for (let rowIndex = 0; rowIndex < rows.length; rowIndex += 1) {
    const row = rows[rowIndex];
    for (const key of referenced) {
      if (!Object.prototype.hasOwnProperty.call(row, key)) {
        return failure('missing-key', `Row ${rowIndex + 1} is missing the "${key}" field.`, warnings);
      }
    }
  }

  if (!query) for (let rowIndex = 0; rowIndex < rows.length; rowIndex += 1) {
    const row = rows[rowIndex];
    if (xType === 'number' || type === 'scatter') {
      const value = row[xKey];
      if (value !== null && (typeof value !== 'number' || !Number.isFinite(value))) {
        return failure('invalid-value', `Row ${rowIndex + 1} field "${xKey}" must be a finite number.`, warnings);
      }
    } else if (xType === 'time') {
      const value = row[xKey];
      if (value !== null && typeof value !== 'string' && typeof value !== 'number') {
        return failure('invalid-value', `Row ${rowIndex + 1} field "${xKey}" must be a date string or timestamp.`, warnings);
      }
    }
    for (const item of series) {
      const value = row[item.key];
      if (value === null) continue;
      if (typeof value !== 'number' || !Number.isFinite(value)) {
        return failure('invalid-value', `Row ${rowIndex + 1} field "${item.key}" must be a finite number.`, warnings);
      }
      if ((type === 'pie' || type === 'donut') && value < 0) {
        return failure('invalid-value', 'Pie and donut charts require non-negative values.', warnings);
      }
    }
  }

  const options = readOptions(root.options, type, warnings);
  if ('code' in options) return failure(options.code, options.message, warnings);

  const spec: ChartSpec = {
    version: CHART_VERSION,
    type,
    title,
    subtitle,
    x: { key: xKey, label: xLabel, type: xType, format: xFormat },
    yLabel: y && typeof y.label === 'string' ? trimTo(y.label, MAX_CHART_TITLE_CHARS) || series[0].name : series[0].name,
    series,
    rows,
    rowCount: rows.length,
    options,
    query,
    dataSource: query ? 'query' : 'values'
  };

  return { ok: true, spec, warnings, summary: chartSummary(spec) };
}

/** Compact context/copy summary. */
export function chartSummary(spec: ChartSpec, sourceName?: string): string {
  const title = spec.title.replace(/["\\\r\n]+/g, ' ').replace(/\s+/g, ' ').trim();
  if (spec.query) {
    const source = sourceName ?? spec.query.source.attachment_id;
    return `[chart: ${spec.type}, "${title}", computed from ${source}]`;
  }
  const points = spec.rowCount === 1 ? '1 point' : `${spec.rowCount} points`;
  return `[chart: ${spec.type}, "${title}", ${points}]`;
}

/** Attach computed rows for rendering without changing the query. */
export function chartWithRows(spec: ChartSpec, rows: ChartRow[]): ChartSpec {
  return { ...spec, rows, rowCount: rows.length };
}

/** Columns required by the x/series encodings, for query-result validation. */
export function chartRequiredColumns(spec: ChartSpec): string[] {
  return [spec.x.key, ...spec.series.map(item => item.key)];
}

const numberFormats = new Map<string, Intl.NumberFormat>();
const dateFormats = new Map<string, Intl.DateTimeFormat>();

function numberFormat(locale: string, options: Intl.NumberFormatOptions): Intl.NumberFormat {
  const key = `${locale}|${JSON.stringify(options)}`;
  let format = numberFormats.get(key);
  if (!format) {
    format = new Intl.NumberFormat(locale, options);
    numberFormats.set(key, format);
  }
  return format;
}

function dateFormat(locale: string): Intl.DateTimeFormat {
  let format = dateFormats.get(locale);
  if (!format) {
    format = new Intl.DateTimeFormat(locale, { year: 'numeric', month: 'short', day: 'numeric' });
    dateFormats.set(locale, format);
  }
  return format;
}

/** App locale; callers may pass one explicitly (tests use `en-US`). */
export function appLocale(): string {
  if (typeof document !== 'undefined' && document.documentElement.lang) return document.documentElement.lang;
  if (typeof navigator !== 'undefined' && navigator.language) return navigator.language;
  return 'en';
}

function compactOptions(currency?: string): Intl.NumberFormatOptions {
  // `notation` is an ES2020 Intl option; the project's TS lib target is older.
  const options: Intl.NumberFormatOptions & { notation?: 'compact' } = {
    minimumFractionDigits: 0,
    maximumFractionDigits: 1
  };
  options.notation = 'compact';
  if (currency) {
    options.style = 'currency';
    options.currency = currency;
  }
  return options;
}

export function formatChartNumber(
  value: number,
  format: ChartValueFormat | null = null,
  locale = appLocale(),
  currency = 'USD'
): string {
  if (!Number.isFinite(value)) return '—';
  switch (format) {
    case 'currency':
      return numberFormat(locale, {
        style: 'currency',
        currency,
        minimumFractionDigits: Number.isInteger(value) ? 0 : 2,
        maximumFractionDigits: 2
      }).format(value);
    case 'percent':
      return numberFormat(locale, { style: 'percent', maximumFractionDigits: 1 }).format(value);
    case 'compact':
      return numberFormat(locale, compactOptions()).format(value);
    case 'date':
      return formatChartDate(value, locale).text;
    default:
      return numberFormat(locale, { maximumFractionDigits: 2 }).format(value);
  }
}

/** Compact axis labels; full precision stays in tooltips and the data table. */
export function formatChartAxisNumber(
  value: number,
  format: ChartValueFormat | null = null,
  locale = appLocale(),
  currency = 'USD'
): string {
  if (!Number.isFinite(value)) return '—';
  if (format === 'date') return formatChartDate(value, locale).text;
  if (format === 'percent') return formatChartNumber(value, 'percent', locale, currency);
  if (format === 'currency') return numberFormat(locale, compactOptions(currency)).format(value);
  return numberFormat(locale, compactOptions()).format(value);
}

export function parseChartDate(value: string | number): number | null {
  if (typeof value === 'number') return Number.isFinite(value) ? value : null;
  const text = value.trim();
  const dateOnly = /^(\d{4})-(\d{2})-(\d{2})$/.exec(text);
  if (dateOnly) {
    const stamp = new Date(Number(dateOnly[1]), Number(dateOnly[2]) - 1, Number(dateOnly[3]), 12).getTime();
    return Number.isFinite(stamp) ? stamp : null;
  }
  const stamp = Date.parse(text);
  return Number.isFinite(stamp) ? stamp : null;
}

export function formatChartDate(value: string | number, locale = appLocale()): { text: string; warning: string | null } {
  const stamp = parseChartDate(value);
  if (stamp === null) {
    return {
      text: String(value),
      warning: `"${String(value).slice(0, 80)}" is not a valid date; showing the raw value.`
    };
  }
  return { text: dateFormat(locale).format(stamp), warning: null };
}

export function formatChartScalar(
  value: ChartScalar,
  format: ChartValueFormat | null = null,
  locale = appLocale(),
  currency = 'USD'
): string {
  if (value === null) return '—';
  if (typeof value === 'boolean') return value ? 'true' : 'false';
  if (typeof value === 'number') return formatChartNumber(value, format, locale, currency);
  if (format === 'date') return formatChartDate(value, locale).text;
  return value;
}

/** Build the display rows for a chart without any rendering concerns. */
export function buildChartModel(spec: ChartSpec, locale = appLocale()): ChartModel {
  const warnings: string[] = [];
  const currency = spec.options.currency;

  const categories: ChartCategory[] = spec.rows.map((row, index) => {
    const raw = row[spec.x.key];
    if (spec.x.type === 'number') {
      const numeric = typeof raw === 'number' && Number.isFinite(raw) ? raw : null;
      return {
        label: numeric === null ? '—' : formatChartNumber(numeric, spec.x.format, locale, currency),
        raw,
        numeric,
        dateMs: null
      };
    }
    if (spec.x.type === 'time') {
      if (raw === null) return { label: '—', raw, numeric: null, dateMs: null };
      const formatted = formatChartDate(raw as string | number, locale);
      if (formatted.warning) warnings.push(`Row ${index + 1}: ${formatted.warning}`);
      return { label: formatted.text, raw, numeric: null, dateMs: parseChartDate(raw as string | number) };
    }
    if (spec.x.format === 'date') {
      if (raw === null) return { label: '—', raw, numeric: null, dateMs: null };
      const formatted = formatChartDate(raw as string | number, locale);
      if (formatted.warning) warnings.push(`Row ${index + 1}: ${formatted.warning}`);
      return { label: formatted.text, raw, numeric: null, dateMs: parseChartDate(raw as string | number) };
    }
    return {
      label: formatChartScalar(raw, spec.x.format, locale, currency),
      raw,
      numeric: null,
      dateMs: null
    };
  });

  const series: ChartSeriesData[] = spec.series.map(item => ({
    key: item.key,
    name: item.name,
    format: item.format,
    values: spec.rows.map(row => {
      const value = row[item.key];
      return typeof value === 'number' && Number.isFinite(value) ? value : null;
    })
  }));

  let yMin = Number.POSITIVE_INFINITY;
  let yMax = Number.NEGATIVE_INFINITY;
  let hasValues = false;

  for (let index = 0; index < spec.rows.length; index += 1) {
    if (spec.options.stacked && spec.type !== 'pie' && spec.type !== 'donut') {
      let positive = 0;
      let negative = 0;
      for (const item of series) {
        const value = item.values[index];
        if (value === null) continue;
        hasValues = true;
        if (value >= 0) positive += value;
        else negative += value;
      }
      if (positive !== 0 || negative !== 0) {
        yMin = Math.min(yMin, negative);
        yMax = Math.max(yMax, positive);
      }
    } else {
      for (const item of series) {
        const value = item.values[index];
        if (value === null) continue;
        hasValues = true;
        yMin = Math.min(yMin, value);
        yMax = Math.max(yMax, value);
      }
    }
  }

  if (!hasValues) {
    yMin = 0;
    yMax = 1;
  } else {
    if (!Number.isFinite(yMin)) yMin = 0;
    if (!Number.isFinite(yMax)) yMax = 0;
  }

  return { categories, series, warnings, hasValues, yMin, yMax };
}

export function chartAriaLabel(spec: ChartSpec, locale = appLocale()): string {
  const model = buildChartModel(spec, locale);
  const kind = CHART_TYPE_LABELS[spec.type];
  const points = spec.rowCount === 1 ? '1 point' : `${spec.rowCount} points`;
  const shape = spec.type === 'pie' || spec.type === 'donut'
    ? `${spec.rowCount} slice${spec.rowCount === 1 ? '' : 's'}`
    : `${spec.series.length} series, ${points}`;
  let range = '';
  if (model.hasValues) {
    const format = spec.series[0]?.format ?? null;
    const low = formatChartNumber(model.yMin, format, locale, spec.options.currency);
    const high = formatChartNumber(model.yMax, format, locale, spec.options.currency);
    range = ` Values range from ${low} to ${high}.`;
  }
  return `${kind} chart titled "${spec.title}". ${shape}.${range} The data table below lists every value.`;
}

/** First `limit` rows of the accessible data table, formatted for display. */
export function chartTable(
  spec: ChartSpec,
  limit = MAX_CHART_DISPLAY_ROWS,
  locale = appLocale()
): ChartTable {
  const model = buildChartModel(spec, locale);
  const headers = [spec.x.label || spec.x.key, ...spec.series.map(item => item.name)];
  const rows: string[][] = [];
  const displayed = Math.min(spec.rowCount, Math.max(0, limit));
  for (let index = 0; index < displayed; index += 1) {
    const row: string[] = [model.categories[index].label];
    for (const item of model.series) {
      const value = item.values[index];
      row.push(value === null ? '' : formatChartNumber(value, item.format, locale, spec.options.currency));
    }
    rows.push(row);
  }
  const truncated = spec.rowCount > displayed;
  return {
    headers,
    rows,
    truncated,
    total: spec.rowCount,
    caption: truncated
      ? `Showing the first ${displayed.toLocaleString(locale)} of ${spec.rowCount.toLocaleString(locale)} rows.`
      : `${spec.rowCount.toLocaleString(locale)} row${spec.rowCount === 1 ? '' : 's'}.`
  };
}

function tsvCell(value: ChartScalar): string {
  if (value === null) return '';
  if (typeof value === 'boolean') return value ? 'true' : 'false';
  if (typeof value === 'number') return Number.isFinite(value) ? String(value) : '';
  return value.replace(/\\/g, '\\\\').replace(/\t/g, '\\t').replace(/\r?\n/g, '\\n');
}

/** Full data as TSV; every row, not the display cap. */
export function chartTsv(spec: ChartSpec): string {
  const headers = [spec.x.label || spec.x.key, ...spec.series.map(item => item.name)];
  const lines = [headers.map(tsvCell).join('\t')];
  for (const row of spec.rows) {
    const cells: ChartScalar[] = [row[spec.x.key]];
    for (const item of spec.series) cells.push(row[item.key]);
    lines.push(cells.map(tsvCell).join('\t'));
  }
  return lines.join('\n');
}

/**
 * Lazy-mount gate: only query-backed charts pay the worker/snapshot path, so
 * only they defer their component mount. Inline-value charts are cheap and
 * render immediately.
 */
export function chartSpecHasQuery(raw: string): boolean {
  const parsed = parseChartSpec(raw);
  return parsed.ok && parsed.spec.query !== null;
}
