import Papa from 'papaparse';

/** Bounded, declarative data transforms. No expressions, eval, SQL or regex. */

export const DATA_QUERY_VERSION = 1 as const;
export const MAX_QUERY_OPERATIONS = 20;
export const MAX_DATA_COLUMNS = 64;
export const MAX_OUTPUT_ROWS = 500;
export const MAX_INPUT_BYTES = 768 * 1024;
export const MAX_FILTER_IN_VALUES = 50;

export type DataScalar = string | number | boolean | null;
export type DataRow = Record<string, DataScalar>;
export type DataFormat = 'csv' | 'tsv' | 'json';

export function dataFormatForAttachment(name: string | null | undefined, mediaType?: string | null): DataFormat {
  const lower = (name ?? '').toLowerCase();
  if (lower.endsWith('.tsv') || lower.endsWith('.tab')) return 'tsv';
  if (lower.endsWith('.json') || mediaType === 'application/json') return 'json';
  return 'csv';
}

export class DataQueryError extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'DataQueryError';
  }
}

export type FilterOperator = 'eq' | 'ne' | 'gt' | 'gte' | 'lt' | 'lte' | 'in' | 'contains' | 'is_null';
export type DeriveOperator = 'add' | 'sub' | 'mul' | 'div';
export type AggregateOperator = 'sum' | 'mean' | 'median' | 'min' | 'max' | 'count' | 'count_distinct';
export type DateTruncUnit = 'hour' | 'day' | 'week' | 'month' | 'year';
export type SortDirection = 'asc' | 'desc';

export type DataOperand = { column: string } | { literal: number };

export type DataFilter = {
  column: string;
  op: FilterOperator;
  value?: DataScalar | DataScalar[];
};

export type DataDerive = {
  as: string;
  op: DeriveOperator;
  left: DataOperand;
  right: DataOperand;
};

export type DataAggregate = {
  column: string;
  op: AggregateOperator;
  as: string;
};

export type DataDateTrunc = { column: string; unit: DateTruncUnit; as: string };
export type DataBin = { column: string; width: number; as: string };
export type DataSort = { column: string; dir: SortDirection };

export type DataQuery = {
  version: typeof DATA_QUERY_VERSION;
  source: { attachment_id: string };
  select: string[];
  filter: DataFilter[];
  derive: DataDerive[];
  group_by: string[];
  aggregate: DataAggregate[];
  date_trunc: DataDateTrunc[];
  bin: DataBin[];
  sort: DataSort[];
  limit: number | null;
};

export type ParsedTable = {
  columns: string[];
  rows: DataRow[];
  warnings: string[];
};

export type ComputedData = {
  columns: string[];
  rows: DataRow[];
  row_count: number;
  truncated: boolean;
  warnings: string[];
};

function isObject(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}

function isFiniteNumber(value: unknown): value is number {
  return typeof value === 'number' && Number.isFinite(value);
}

function isScalar(value: unknown): value is DataScalar {
  return value === null || typeof value === 'string' || typeof value === 'boolean' || isFiniteNumber(value);
}

function objectKeys(value: Record<string, unknown>, allowed: readonly string[], label: string): void {
  for (const key of Object.keys(value)) {
    if (!allowed.includes(key)) throw new DataQueryError(`${label} has an unknown field "${key}".`);
  }
}

function stringValue(value: unknown, label: string): string {
  if (typeof value !== 'string' || !value.trim() || value.length > 128) {
    throw new DataQueryError(`${label} must be a non-empty string of at most 128 characters.`);
  }
  return value;
}

function stringList(value: unknown, label: string, allowEmpty = false): string[] {
  if (!Array.isArray(value) || (!allowEmpty && value.length === 0)) {
    throw new DataQueryError(`${label} must be a non-empty array.`);
  }
  if (value.length > MAX_DATA_COLUMNS) throw new DataQueryError(`${label} cannot exceed ${MAX_DATA_COLUMNS} columns.`);
  const result: string[] = [];
  for (const item of value) result.push(stringValue(item, `${label} item`));
  return result;
}

function attachmentId(value: unknown): string {
  const id = stringValue(value, 'source.attachment_id');
  if (!/^[A-Za-z0-9_-]{1,200}$/.test(id)) {
    throw new DataQueryError('source.attachment_id contains unsupported characters.');
  }
  return id;
}

function operand(value: unknown, label: string): DataOperand {
  if (!isObject(value)) throw new DataQueryError(`${label} must be an object.`);
  objectKeys(value, ['column', 'literal'], label);
  const hasColumn = value.column !== undefined;
  const hasLiteral = value.literal !== undefined;
  if (hasColumn === hasLiteral) throw new DataQueryError(`${label} needs exactly one of column or literal.`);
  if (hasColumn) return { column: stringValue(value.column, `${label}.column`) };
  if (!isFiniteNumber(value.literal)) throw new DataQueryError(`${label}.literal must be a finite number.`);
  return { literal: value.literal };
}

function filterValue(op: FilterOperator, value: unknown, label: string): DataScalar | DataScalar[] | undefined {
  if (op === 'is_null') {
    if (value !== undefined) throw new DataQueryError(`${label} is_null cannot have a value.`);
    return undefined;
  }
  if (op === 'in') {
    if (!Array.isArray(value) || value.length === 0 || value.length > MAX_FILTER_IN_VALUES) {
      throw new DataQueryError(`${label} in needs between 1 and ${MAX_FILTER_IN_VALUES} values.`);
    }
    if (value.some(item => !isScalar(item) || item === null)) {
      throw new DataQueryError(`${label} in values must be non-null scalars.`);
    }
    const types = new Set(value.map(item => typeof item));
    if (types.size !== 1) throw new DataQueryError(`${label} in values must share one type.`);
    return value as DataScalar[];
  }
  if (op === 'contains') {
    if (typeof value !== 'string') throw new DataQueryError(`${label} contains needs a string.`);
    return value;
  }
  if (!isScalar(value)) throw new DataQueryError(`${label} has an invalid value.`);
  if ((op === 'gt' || op === 'gte' || op === 'lt' || op === 'lte')
    && typeof value !== 'number' && typeof value !== 'string') {
    throw new DataQueryError(`${label} ${op} needs a number or string.`);
  }
  return value;
}

/** Strict query parser. Unknown fields and operations are rejected. */
export function parseDataQuery(value: unknown): DataQuery {
  if (!isObject(value)) throw new DataQueryError('data.query must be an object.');
  objectKeys(value, ['version', 'source', 'select', 'filter', 'derive', 'group_by', 'aggregate', 'date_trunc', 'bin', 'sort', 'limit'], 'data.query');
  if (value.version !== DATA_QUERY_VERSION) throw new DataQueryError('data.query.version must be 1.');
  if (!isObject(value.source)) throw new DataQueryError('data.query.source must be an object.');
  objectKeys(value.source, ['attachment_id'], 'data.query.source');
  const source = { attachment_id: attachmentId(value.source.attachment_id) };

  const select = value.select === undefined ? [] : stringList(value.select, 'data.query.select');
  const group_by = value.group_by === undefined ? [] : stringList(value.group_by, 'data.query.group_by');

  const filter: DataFilter[] = [];
  if (value.filter !== undefined) {
    if (!Array.isArray(value.filter)) throw new DataQueryError('data.query.filter must be an array.');
    for (const entry of value.filter) {
      if (!isObject(entry)) throw new DataQueryError('Every filter must be an object.');
      objectKeys(entry, ['column', 'op', 'value'], 'filter');
      const op = entry.op;
      if (typeof op !== 'string' || !['eq', 'ne', 'gt', 'gte', 'lt', 'lte', 'in', 'contains', 'is_null'].includes(op)) {
        throw new DataQueryError('filter has an unsupported op.');
      }
      filter.push({
        column: stringValue(entry.column, 'filter.column'),
        op: op as FilterOperator,
        value: filterValue(op as FilterOperator, entry.value, 'filter')
      });
    }
  }

  const derive: DataDerive[] = [];
  if (value.derive !== undefined) {
    if (!Array.isArray(value.derive)) throw new DataQueryError('data.query.derive must be an array.');
    for (const entry of value.derive) {
      if (!isObject(entry)) throw new DataQueryError('Every derive must be an object.');
      objectKeys(entry, ['as', 'op', 'left', 'right'], 'derive');
      const op = entry.op;
      if (typeof op !== 'string' || !['add', 'sub', 'mul', 'div'].includes(op)) {
        throw new DataQueryError('derive has an unsupported op.');
      }
      derive.push({
        as: stringValue(entry.as, 'derive.as'),
        op: op as DeriveOperator,
        left: operand(entry.left, 'derive.left'),
        right: operand(entry.right, 'derive.right')
      });
    }
  }

  const date_trunc: DataDateTrunc[] = [];
  if (value.date_trunc !== undefined) {
    const entries = Array.isArray(value.date_trunc) ? value.date_trunc : [value.date_trunc];
    for (const entry of entries) {
      if (!isObject(entry)) throw new DataQueryError('Every date_trunc must be an object.');
      objectKeys(entry, ['column', 'unit', 'as'], 'date_trunc');
      const unit = entry.unit;
      if (typeof unit !== 'string' || !['hour', 'day', 'week', 'month', 'year'].includes(unit)) {
        throw new DataQueryError('date_trunc has an unsupported unit.');
      }
      const column = stringValue(entry.column, 'date_trunc.column');
      date_trunc.push({
        column,
        unit: unit as DateTruncUnit,
        as: entry.as === undefined ? column : stringValue(entry.as, 'date_trunc.as')
      });
    }
  }

  const bin: DataBin[] = [];
  if (value.bin !== undefined) {
    const entries = Array.isArray(value.bin) ? value.bin : [value.bin];
    for (const entry of entries) {
      if (!isObject(entry)) throw new DataQueryError('Every bin must be an object.');
      objectKeys(entry, ['column', 'width', 'as'], 'bin');
      if (!isFiniteNumber(entry.width) || entry.width <= 0 || entry.width > 1_000_000_000) {
        throw new DataQueryError('bin.width must be greater than 0 and at most 1e9.');
      }
      const column = stringValue(entry.column, 'bin.column');
      bin.push({
        column,
        width: entry.width,
        as: entry.as === undefined ? column : stringValue(entry.as, 'bin.as')
      });
    }
  }

  const aggregate: DataAggregate[] = [];
  if (value.aggregate !== undefined) {
    if (!Array.isArray(value.aggregate)) throw new DataQueryError('data.query.aggregate must be an array.');
    for (const entry of value.aggregate) {
      if (!isObject(entry)) throw new DataQueryError('Every aggregate must be an object.');
      objectKeys(entry, ['column', 'op', 'as'], 'aggregate');
      const op = entry.op;
      if (typeof op !== 'string' || !['sum', 'mean', 'median', 'min', 'max', 'count', 'count_distinct'].includes(op)) {
        throw new DataQueryError('aggregate has an unsupported op.');
      }
      const column = stringValue(entry.column, 'aggregate.column');
      aggregate.push({
        column,
        op: op as AggregateOperator,
        as: entry.as === undefined ? `${op}_${column}` : stringValue(entry.as, 'aggregate.as')
      });
    }
  }

  const sort: DataSort[] = [];
  if (value.sort !== undefined) {
    if (!Array.isArray(value.sort)) throw new DataQueryError('data.query.sort must be an array.');
    for (const entry of value.sort) {
      if (!isObject(entry)) throw new DataQueryError('Every sort must be an object.');
      objectKeys(entry, ['column', 'dir'], 'sort');
      const dir = entry.dir;
      if (dir !== 'asc' && dir !== 'desc') throw new DataQueryError('sort.dir must be asc or desc.');
      sort.push({ column: stringValue(entry.column, 'sort.column'), dir });
    }
  }

  let limit: number | null = null;
  if (value.limit !== undefined) {
    if (!isFiniteNumber(value.limit) || !Number.isInteger(value.limit) || value.limit < 1 || value.limit > MAX_OUTPUT_ROWS) {
      throw new DataQueryError(`data.query.limit must be an integer between 1 and ${MAX_OUTPUT_ROWS}.`);
    }
    limit = value.limit;
  }

  if (filter.length + derive.length + date_trunc.length + bin.length + aggregate.length + sort.length > MAX_QUERY_OPERATIONS) {
    throw new DataQueryError(`A data query is limited to ${MAX_QUERY_OPERATIONS} operations.`);
  }

  return { version: 1, source, select, filter, derive, group_by, aggregate, date_trunc, bin, sort, limit };
}

export function validateDataQuery(value: unknown): { ok: true; query: DataQuery } | { ok: false; error: string } {
  try {
    return { ok: true, query: parseDataQuery(value) };
  } catch (cause) {
    return { ok: false, error: cause instanceof Error ? cause.message : 'Invalid data query.' };
  }
}

function nullRow(): DataRow {
  return Object.create(null) as DataRow;
}

function copyRow(row: DataRow): DataRow {
  return Object.assign(nullRow(), row);
}

function numberCell(row: DataRow, column: string, label: string): number | null {
  const value = row[column];
  if (value === undefined || value === null) return null;
  if (typeof value !== 'number' || !Number.isFinite(value)) {
    throw new DataQueryError(`${label} column "${column}" contains a non-number value.`);
  }
  return value;
}

function operandValue(row: DataRow, operandValue: DataOperand): number | null {
  if ('literal' in operandValue) return operandValue.literal;
  return numberCell(row, operandValue.column, 'Derive');
}

function applyFilter(row: DataRow, filter: DataFilter): boolean {
  const cell = row[filter.column] ?? null;
  const value = filter.value;
  if (filter.op === 'is_null') return cell === null;
  if (filter.op === 'in') {
    if (!Array.isArray(value)) throw new DataQueryError('The in filter has no values.');
    if (cell === null) return false;
    if (!value.some(candidate => typeof candidate === typeof cell)) {
      throw new DataQueryError(`Filter type mismatch for "${filter.column}".`);
    }
    return value.some(candidate => candidate === cell);
  }
  if (filter.op === 'contains') {
    if (cell === null) return false;
    if (typeof cell !== 'string' || typeof value !== 'string') {
      throw new DataQueryError(`Filter type mismatch for "${filter.column}".`);
    }
    return cell.includes(value);
  }
  if (filter.op === 'eq' || filter.op === 'ne') {
    if (value === null) return filter.op === 'eq' ? cell === null : cell !== null;
    if (cell === null) return filter.op === 'ne';
    if (typeof cell !== typeof value) throw new DataQueryError(`Filter type mismatch for "${filter.column}".`);
    return filter.op === 'eq' ? cell === value : cell !== value;
  }
  if (cell === null) return false;
  if (typeof cell !== typeof value || (typeof cell !== 'number' && typeof cell !== 'string')) {
    throw new DataQueryError(`Filter type mismatch for "${filter.column}".`);
  }
  const left = cell as number | string;
  const right = value as number | string;
  if (filter.op === 'gt') return left > right;
  if (filter.op === 'gte') return left >= right;
  if (filter.op === 'lt') return left < right;
  return left <= right;
}

function truncateDate(value: DataScalar, unit: DateTruncUnit): string | null {
  if (value === null) return null;
  if (typeof value !== 'string') throw new DataQueryError('date_trunc requires ISO date strings.');
  if (!/^\d{4}-\d{2}-\d{2}(?:[T ].*)?$/.test(value.trim())) return null;
  const stamp = Date.parse(value);
  if (!Number.isFinite(stamp)) return null;
  const date = new Date(stamp);
  if (unit === 'hour') return `${date.toISOString().slice(0, 13)}:00:00.000Z`;
  if (unit === 'day') return date.toISOString().slice(0, 10);
  if (unit === 'month') return date.toISOString().slice(0, 7);
  if (unit === 'year') return date.toISOString().slice(0, 4);
  const day = date.getUTCDay();
  const offset = (day + 6) % 7;
  date.setUTCDate(date.getUTCDate() - offset);
  date.setUTCHours(0, 0, 0, 0);
  return date.toISOString().slice(0, 10);
}

function typedKey(value: DataScalar): string {
  return value === null ? 'null' : `${typeof value}:${String(value)}`;
}

function compareScalar(left: DataScalar, right: DataScalar): number {
  if (left === null || right === null) {
    if (left === null && right === null) return 0;
    return left === null ? 1 : -1;
  }
  if (typeof left !== typeof right) throw new DataQueryError('Sort column contains mixed value types.');
  if (left < right) return -1;
  if (left > right) return 1;
  return 0;
}

function aggregateValues(values: DataScalar[], op: AggregateOperator): DataScalar {
  if (op === 'count') return values.filter(value => value !== null).length;
  if (op === 'count_distinct') return new Set(values.filter(value => value !== null).map(typedKey)).size;
  const numbers = values.filter((value): value is number => value !== null).map(value => {
    if (typeof value !== 'number' || !Number.isFinite(value)) {
      throw new DataQueryError('Aggregate column contains a non-number value.');
    }
    return value;
  });
  if (op === 'sum') return numbers.length ? numbers.reduce((sum, value) => sum + value, 0) : null;
  if (op === 'mean') return numbers.length ? numbers.reduce((sum, value) => sum + value, 0) / numbers.length : null;
  if (op === 'median') {
    if (!numbers.length) return null;
    const ordered = [...numbers].sort((a, b) => a - b);
    const middle = Math.floor(ordered.length / 2);
    return ordered.length % 2 ? ordered[middle] : (ordered[middle - 1] + ordered[middle]) / 2;
  }
  if (!numbers.length) return null;
  let result = numbers[0];
  for (const value of numbers.slice(1)) {
    result = op === 'min' ? Math.min(result, value) : Math.max(result, value);
  }
  return result;
}

/** Execute a parsed query against parsed rows. Never mutates the input rows. */
export function runDataQuery(table: ParsedTable, query: DataQuery): ComputedData {
  if (table.columns.length > MAX_DATA_COLUMNS) throw new DataQueryError(`A table is limited to ${MAX_DATA_COLUMNS} columns.`);
  const warnings = [...table.warnings];
  let columns = [...table.columns];
  let rows = table.rows.map(copyRow);

  const hasColumn = (column: string): boolean => columns.includes(column);
  const ensureColumn = (column: string, label: string): void => {
    if (!hasColumn(column)) throw new DataQueryError(`${label} references unknown column "${column}".`);
  };
  const setColumn = (column: string): void => {
    if (!columns.includes(column)) {
      if (columns.length >= MAX_DATA_COLUMNS) throw new DataQueryError(`A result is limited to ${MAX_DATA_COLUMNS} columns.`);
      columns.push(column);
    }
  };

  for (const filter of query.filter) ensureColumn(filter.column, 'Filter');
  if (query.filter.length) rows = rows.filter(row => query.filter.every(filter => applyFilter(row, filter)));

  for (const derive of query.derive) {
    if ('column' in derive.left) ensureColumn(derive.left.column, 'Derive');
    if ('column' in derive.right) ensureColumn(derive.right.column, 'Derive');
    rows = rows.map(row => {
      const left = operandValue(row, derive.left);
      const right = operandValue(row, derive.right);
      if (left === null || right === null) return { ...row, [derive.as]: null };
      let value: number;
      if (derive.op === 'add') value = left + right;
      else if (derive.op === 'sub') value = left - right;
      else if (derive.op === 'mul') value = left * right;
      else value = right === 0 ? Number.NaN : left / right;
      return { ...row, [derive.as]: Number.isFinite(value) ? value : null };
    });
    setColumn(derive.as);
  }

  let invalidDates = 0;
  for (const truncate of query.date_trunc) {
    ensureColumn(truncate.column, 'date_trunc');
    rows = rows.map(row => {
      const next = truncateDate(row[truncate.column] ?? null, truncate.unit);
      if (next === null && row[truncate.column] !== null) invalidDates += 1;
      return { ...row, [truncate.as]: next };
    });
    setColumn(truncate.as);
  }
  if (invalidDates) warnings.push(`${invalidDates} date value${invalidDates === 1 ? '' : 's'} could not be parsed.`);

  for (const bin of query.bin) {
    ensureColumn(bin.column, 'bin');
    rows = rows.map(row => {
      const value = row[bin.column] ?? null;
      if (value === null) return { ...row, [bin.as]: null };
      if (typeof value !== 'number' || !Number.isFinite(value)) throw new DataQueryError(`bin column "${bin.column}" contains a non-number value.`);
      return { ...row, [bin.as]: Math.floor(value / bin.width) * bin.width };
    });
    setColumn(bin.as);
  }

  const hasGroup = query.group_by.length > 0;
  const hasAggregate = query.aggregate.length > 0;
  if (hasGroup || hasAggregate) {
    for (const column of query.group_by) ensureColumn(column, 'group_by');
    for (const aggregate of query.aggregate) ensureColumn(aggregate.column, 'Aggregate');
    const outputColumns = [...query.group_by, ...query.aggregate.map(item => item.as)];
    if (new Set(outputColumns).size !== outputColumns.length) throw new DataQueryError('Aggregate aliases must be unique.');
    if (outputColumns.length > MAX_DATA_COLUMNS) throw new DataQueryError(`A result is limited to ${MAX_DATA_COLUMNS} columns.`);

    const groups = new Map<string, DataRow[]>();
    for (const row of rows) {
      const key = query.group_by.map(column => typedKey(row[column] ?? null)).join('|');
      const group = groups.get(key);
      if (group) group.push(row);
      else groups.set(key, [row]);
    }
    if (!hasGroup && !rows.length) groups.set('', []);

    const result: DataRow[] = [];
    for (const groupRows of groups.values()) {
      const next = nullRow();
      for (const column of query.group_by) next[column] = (groupRows[0]?.[column] ?? null) as DataScalar;
      for (const aggregate of query.aggregate) {
        next[aggregate.as] = aggregateValues(groupRows.map(row => row[aggregate.column] ?? null), aggregate.op);
      }
      result.push(next);
    }
    rows = result;
    columns = outputColumns;
  }

  if (query.select.length) {
    for (const column of query.select) ensureColumn(column, 'select');
    columns = [...query.select];
    rows = rows.map(row => {
      const next = nullRow();
      for (const column of columns) next[column] = row[column] ?? null;
      return next;
    });
  }
  if (columns.length > MAX_DATA_COLUMNS) throw new DataQueryError(`A result is limited to ${MAX_DATA_COLUMNS} columns.`);

  if (query.sort.length) {
    for (const sort of query.sort) ensureColumn(sort.column, 'sort');
    rows = [...rows].sort((left, right) => {
      for (const sort of query.sort) {
        const a = left[sort.column] ?? null;
        const b = right[sort.column] ?? null;
        if (a === null && b === null) continue;
        if (a === null) return 1;
        if (b === null) return -1;
        const compared = compareScalar(a, b);
        if (compared !== 0) return sort.dir === 'desc' ? -compared : compared;
      }
      return 0;
    });
  }

  const cap = Math.min(query.limit ?? MAX_OUTPUT_ROWS, MAX_OUTPUT_ROWS);
  const beforeCap = rows.length;
  const truncated = beforeCap > cap;
  rows = rows.slice(0, cap);
  if (truncated) warnings.push(`Output truncated from ${beforeCap.toLocaleString()} to ${cap.toLocaleString()} rows.`);

  return {
    columns,
    rows,
    row_count: rows.length,
    truncated,
    warnings
  };
}

function makeHeaders(values: string[]): string[] {
  const seen = new Map<string, number>();
  return values.map((value, index) => {
    let base = value.replace(/^\uFEFF/, '').trim();
    if (!base) base = `column_${index + 1}`;
    const count = seen.get(base) ?? 0;
    seen.set(base, count + 1);
    return count === 0 ? base : `${base} (${count + 1})`;
  });
}

function coerceCell(value: string): DataScalar {
  const trimmed = value.trim();
  if (!trimmed) return null;
  if (/^(true|false)$/i.test(trimmed)) return trimmed.toLowerCase() === 'true';
  if (/^-?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?$/.test(trimmed)) {
    const number = Number(trimmed);
    if (Number.isFinite(number)) return number;
  }
  return value;
}

function sniffDelimiter(firstLine: string, format: DataFormat): string {
  if (format === 'tsv') return '\t';
  const candidates = [',', '\t', ';', '|'];
  let best = ',';
  let bestCount = -1;
  for (const candidate of candidates) {
    const count = firstLine.split(candidate).length - 1;
    if (count > bestCount) {
      best = candidate;
      bestCount = count;
    }
  }
  return bestCount > 0 ? best : ',';
}

function parseDelimited(text: string, format: DataFormat): ParsedTable {
  const firstLine = text.split(/\r?\n/, 1)[0] ?? '';
  const delimiter = sniffDelimiter(firstLine, format);
  const parsed = Papa.parse<string[]>(text, {
    delimiter,
    skipEmptyLines: 'greedy',
    header: false
  });
  const fatal = parsed.errors.filter(error => error.code === 'MissingQuotes' || error.code === 'InvalidQuotes');
  if (fatal.length) throw new DataQueryError('The attachment could not be parsed as delimited text.');
  const warnings: string[] = [];
  for (const error of parsed.errors.slice(0, 8)) {
    warnings.push(`Delimited data warning: ${error.message}`);
  }
  const data = parsed.data.filter((row): row is string[] => Array.isArray(row));
  if (!data.length) return { columns: [], rows: [], warnings: ['The attachment is empty.'] };

  const columns = makeHeaders(data[0]);
  if (columns.length > MAX_DATA_COLUMNS) throw new DataQueryError(`A table is limited to ${MAX_DATA_COLUMNS} columns.`);
  const rows: DataRow[] = [];
  for (const source of data.slice(1)) {
    if (source.length > columns.length) warnings.push('Some rows had more cells than headers; extra cells were ignored.');
    const row = nullRow();
    for (let index = 0; index < columns.length; index += 1) {
      row[columns[index]] = coerceCell(source[index] ?? '');
    }
    rows.push(row);
  }
  return { columns, rows, warnings };
}

function flattenJsonRow(value: unknown): DataRow {
  if (!isObject(value)) throw new DataQueryError('JSON rows must be objects.');
  const row = nullRow();
  for (const [key, child] of Object.entries(value)) {
    if (isScalar(child)) {
      row[key] = child;
      continue;
    }
    if (isObject(child)) {
      for (const [nestedKey, nestedValue] of Object.entries(child)) {
        if (!isScalar(nestedValue)) throw new DataQueryError('JSON rows may only nest one level.');
        row[`${key}.${nestedKey}`] = nestedValue;
      }
      continue;
    }
    throw new DataQueryError('JSON rows must contain scalar values.');
  }
  return row;
}

function parseJson(text: string): ParsedTable {
  let parsed: unknown;
  try {
    parsed = JSON.parse(text);
  } catch {
    throw new DataQueryError('The attachment is not valid JSON.');
  }
  let values: unknown;
  if (Array.isArray(parsed)) {
    values = parsed;
  } else if (isObject(parsed)) {
    const arrays = Object.values(parsed).filter(Array.isArray);
    if (arrays.length !== 1) throw new DataQueryError('JSON must be an array or an object with one array property.');
    values = arrays[0];
  } else {
    throw new DataQueryError('JSON must be an array or an object with one array property.');
  }
  if (!Array.isArray(values)) throw new DataQueryError('Unsupported JSON shape.');
  const rows: DataRow[] = [];
  const columns: string[] = [];
  const seen = new Set<string>();
  for (const item of values) {
    const row = flattenJsonRow(item);
    for (const key of Object.keys(row)) {
      if (!seen.has(key)) {
        seen.add(key);
        columns.push(key);
        if (columns.length > MAX_DATA_COLUMNS) throw new DataQueryError(`A table is limited to ${MAX_DATA_COLUMNS} columns.`);
      }
    }
    rows.push(row);
  }
  return { columns, rows, warnings: [] };
}

export function parseTabularBytes(bytes: ArrayBuffer, format: DataFormat): ParsedTable {
  if (bytes.byteLength > MAX_INPUT_BYTES) throw new DataQueryError('The attachment is too large for local analysis.');
  let text: string;
  try {
    text = new TextDecoder('utf-8', { fatal: true }).decode(new Uint8Array(bytes));
  } catch {
    throw new DataQueryError('The attachment is not valid UTF-8 text.');
  }
  text = text.replace(/^\uFEFF/, '');
  if (!text.trim()) return { columns: [], rows: [], warnings: ['The attachment is empty.'] };
  return format === 'json' ? parseJson(text) : parseDelimited(text, format);
}

export function computeDataQuery(bytes: ArrayBuffer, query: DataQuery, format: DataFormat): ComputedData {
  return runDataQuery(parseTabularBytes(bytes, format), query);
}
