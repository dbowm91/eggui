import type { JsonObject, JsonValue, WidgetComponentNode } from './a2ui';

export type WidgetAction = {
  event: {
    name: string;
    context?: JsonValue;
  };
};

export type NormalizedComponent = {
  props: JsonObject;
  children: string[];
  error: string | null;
  unsupported: boolean;
  warnings: string[];
};

type PropKind =
  | 'string'
  | 'number'
  | 'boolean'
  | 'enum'
  | 'stringArray'
  | 'json'
  | 'bindingNumber'
  | 'bindingString'
  | 'bindingBoolean'
  | 'bindingChoice'
  | 'tableRows'
  | 'options'
  | 'tabs'
  | 'checks'
  | 'action';

type PropSpec = {
  kind: PropKind;
  required?: boolean;
  values?: readonly string[];
  default?: JsonValue;
  min?: number;
  max?: number;
};

type ComponentSchema = {
  props: Record<string, PropSpec>;
};

const TEXT_BYTES = 8 * 1024;
const MAX_TABLE_ROWS = 2_000;
const MAX_OPTIONS = 50;
const MAX_TABS = 12;
const MAX_CHECKS = 8;

export const CATALOG_COMPONENT_NAMES = [
  'Chart', 'Table', 'Card', 'Text', 'Row', 'Column', 'List', 'Metric',
  'Callout', 'Divider', 'Tabs', 'Progress', 'Button', 'TextField',
  'CheckBox', 'ChoicePicker', 'Slider'
] as const;

function isObject(value: unknown): value is JsonObject {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}

function truncateText(value: string): string {
  const encoder = new TextEncoder();
  if (encoder.encode(value).length <= TEXT_BYTES) return value;
  let used = 0;
  let result = '';
  for (const character of value) {
    const size = encoder.encode(character).length;
    if (used + size > TEXT_BYTES) break;
    used += size;
    result += character;
  }
  return result;
}

function capStrings(value: JsonValue, warnings: string[], label: string): JsonValue {
  if (typeof value === 'string') {
    const next = truncateText(value);
    if (next !== value) warnings.push(`${label} was shortened to 8 KiB.`);
    return next;
  }
  if (Array.isArray(value)) return value.map(item => capStrings(item, warnings, label));
  if (isObject(value)) {
    const result: JsonObject = {};
    for (const [key, child] of Object.entries(value)) result[key] = capStrings(child, warnings, label);
    return result;
  }
  return value;
}

function clone(value: JsonValue): JsonValue {
  return JSON.parse(JSON.stringify(value)) as JsonValue;
}

function normalized(value: JsonValue): { ok: true; value: JsonValue } {
  return { ok: true, value };
}

function invalid(warning?: string): { ok: false; warning?: string } {
  return { ok: false, warning };
}

function normalizeValue(
  spec: PropSpec,
  value: JsonValue,
  warnings: string[],
  label: string
): { ok: true; value: JsonValue } | { ok: false; warning?: string } {
  switch (spec.kind) {
    case 'string':
      if (typeof value !== 'string') return invalid(`${label} must be text.`);
      {
        const next = truncateText(value);
        if (next !== value) warnings.push(`${label} was shortened to 8 KiB.`);
        return normalized(next);
      }
    case 'number':
      return typeof value === 'number' && Number.isFinite(value)
        ? normalized(value)
        : invalid(`${label} must be a number.`);
    case 'boolean':
      return typeof value === 'boolean' ? normalized(value) : invalid(`${label} must be true or false.`);
    case 'enum':
      return typeof value === 'string' && spec.values?.includes(value)
        ? normalized(value)
        : invalid(`${label} has an unsupported value.`);
    case 'stringArray':
      if (!Array.isArray(value) || value.some(item => typeof item !== 'string')) {
        return invalid(`${label} must be a list of text values.`);
      }
      {
        let shortened = false;
        const items = value.map(item => {
          const next = truncateText(item as string);
          if (next !== (item as string)) shortened = true;
          return next;
        });
        if (shortened) warnings.push(`${label} was shortened to 8 KiB.`);
        return normalized(items);
      }
    case 'json':
      return normalized(capStrings(clone(value), warnings, label));
    case 'bindingNumber':
      if (typeof value === 'number' && Number.isFinite(value)) return normalized(value);
      return isBinding(value) ? normalized(value) : invalid(`${label} must be a number or a data path.`);
    case 'bindingString':
      if (typeof value === 'string') return normalized(truncateText(value));
      return isBinding(value) ? normalized(value) : invalid(`${label} must be text or a data path.`);
    case 'bindingBoolean':
      if (typeof value === 'boolean') return normalized(value);
      return isBinding(value) ? normalized(value) : invalid(`${label} must be true/false or a data path.`);
    case 'bindingChoice':
      if (typeof value === 'string' || Array.isArray(value) && value.every(item => typeof item === 'string')) {
        return normalized(value);
      }
      return isBinding(value) ? normalized(value) : invalid(`${label} must be a value or a data path.`);
    case 'tableRows':
      return normalizeTableRows(value, label, warnings);
    case 'options':
      return normalizeOptions(value, label);
    case 'tabs':
      return normalizeTabs(value, label);
    case 'checks':
      return normalizeChecks(value, label);
    case 'action':
      return normalizeAction(value, warnings, label);
  }
}

function isBinding(value: JsonValue): boolean {
  return isObject(value) && Object.keys(value).length === 1
    && typeof value['@path'] === 'string' && value['@path'].startsWith('/');
}

function normalizeTableRows(value: JsonValue, label: string, warnings: string[]): { ok: true; value: JsonValue } | { ok: false; warning?: string } {
  if (!Array.isArray(value)) return invalid(`${label} must be a list of rows.`);
  const rows: JsonValue[] = [];
  let shortened = false;
  if (value.length > MAX_TABLE_ROWS) warnings.push(`${label} is limited to ${MAX_TABLE_ROWS} rows.`);
  for (const row of value.slice(0, MAX_TABLE_ROWS)) {
    if (!Array.isArray(row)) return invalid(`${label} rows must be lists of text cells.`);
    rows.push(row.map(cell => {
      if (cell === null || typeof cell === 'string' || typeof cell === 'number' || typeof cell === 'boolean') {
        if (typeof cell !== 'string') return cell;
        const next = truncateText(cell);
        if (next !== cell) shortened = true;
        return next;
      }
      return '';
    }));
  }
  if (shortened) warnings.push(`${label} was shortened to 8 KiB.`);
  return normalized(rows);
}

function normalizeOptions(value: JsonValue, label: string): { ok: true; value: JsonValue } | { ok: false; warning?: string } {
  if (!Array.isArray(value)) return invalid(`${label} must be a list.`);
  const options: JsonValue[] = [];
  for (const option of value.slice(0, MAX_OPTIONS)) {
    if (typeof option === 'string') {
      const text = truncateText(option);
      options.push({ value: text, label: text });
      continue;
    }
    if (!isObject(option) || typeof option.value !== 'string' || typeof option.label !== 'string') {
      return invalid(`${label} options need value and label text.`);
    }
    options.push({ value: truncateText(option.value), label: truncateText(option.label) });
  }
  return normalized(options);
}

function normalizeTabs(value: JsonValue, label: string): { ok: true; value: JsonValue } | { ok: false; warning?: string } {
  if (!Array.isArray(value) || !value.length) return invalid(`${label} must be a non-empty list.`);
  const tabs: JsonValue[] = [];
  const seen = new Set<string>();
  for (const tab of value.slice(0, MAX_TABS)) {
    if (!isObject(tab) || typeof tab.id !== 'string' || typeof tab.title !== 'string' || typeof tab.child !== 'string') {
      return invalid(`${label} tabs need id, title and child.`);
    }
    if (!tab.id.trim() || !tab.title.trim() || seen.has(tab.id)) {
      return invalid(`${label} tabs need unique non-empty ids and titles.`);
    }
    seen.add(tab.id);
    tabs.push({
      id: truncateText(tab.id),
      title: truncateText(tab.title),
      child: truncateText(tab.child)
    });
  }
  return normalized(tabs);
}

function normalizeChecks(value: JsonValue, label: string): { ok: true; value: JsonValue } | { ok: false; warning?: string } {
  if (!Array.isArray(value)) return invalid(`${label} must be a list.`);
  const checks: JsonValue[] = [];
  for (const candidate of value.slice(0, MAX_CHECKS)) {
    const check: JsonObject = typeof candidate === 'string' ? { kind: candidate } : candidate as JsonObject;
    if (!isObject(check)) return invalid(`${label} checks must be objects.`);
    const kind = typeof check.kind === 'string' ? check.kind : check.type;
    if (kind !== 'required' && kind !== 'email' && kind !== 'minLength' && kind !== 'maxLength') {
      return invalid(`${label} has an unsupported check.`);
    }
    const normalizedCheck: JsonObject = { kind };
    if (typeof check.value === 'string') normalizedCheck.value = truncateText(check.value);
    else if (typeof check.value === 'number' && Number.isFinite(check.value)) normalizedCheck.value = check.value;
    if (typeof check.message === 'string') normalizedCheck.message = truncateText(check.message);
    checks.push(normalizedCheck);
  }
  return normalized(checks);
}

function normalizeAction(
  value: JsonValue,
  warnings: string[],
  label: string
): { ok: true; value: JsonValue } | { ok: false; warning?: string } {
  if (!isObject(value) || !isObject(value.event)) return invalid(`${label} must contain an event.`);
  const event = value.event;
  if (typeof event.name !== 'string' || !event.name.trim()) return invalid(`${label} event needs a name.`);
  const action: JsonObject = { event: { name: truncateText(event.name.trim()) } };
  if (event.context !== undefined) {
    (action.event as JsonObject).context = capStrings(clone(event.context), warnings, label);
  }
  if (event.context === undefined) {
    // It is valid to have no context; the dispatcher will show a note if the
    // resulting text is empty.
  }
  return normalized(action);
}

const STRING = { kind: 'string' } as const;
const OPTIONAL_STRING = { kind: 'string' } as const;
const NUMBER = { kind: 'number' } as const;
const BOOLEAN = { kind: 'boolean' } as const;

const CATALOG_SCHEMAS: Record<string, ComponentSchema> = {
  Chart: {
    props: {
      spec: { kind: 'json' },
      version: NUMBER,
      type: STRING,
      title: STRING,
      subtitle: STRING,
      x: { kind: 'json' },
      y: { kind: 'json' },
      series: { kind: 'json' },
      data: { kind: 'json' },
      options: { kind: 'json' }
    }
  },
  Table: {
    props: {
      columns: { kind: 'stringArray', required: true },
      rows: { kind: 'tableRows', required: true },
      caption: OPTIONAL_STRING
    }
  },
  Card: {
    props: {
      title: OPTIONAL_STRING,
      child: OPTIONAL_STRING,
      children: { kind: 'stringArray' }
    }
  },
  Text: {
    props: {
      text: { kind: 'string', required: true },
      variant: { kind: 'enum', values: ['body', 'caption', 'title', 'code'], default: 'body' }
    }
  },
  Row: {
    props: {
      children: { kind: 'stringArray', required: true },
      gap: { kind: 'enum', values: ['sm', 'md', 'lg'], default: 'md' },
      align: { kind: 'enum', values: ['start', 'center', 'end', 'stretch'], default: 'stretch' },
      justify: { kind: 'enum', values: ['start', 'center', 'end', 'between'], default: 'start' }
    }
  },
  Column: {
    props: {
      children: { kind: 'stringArray', required: true },
      gap: { kind: 'enum', values: ['sm', 'md', 'lg'], default: 'md' },
      align: { kind: 'enum', values: ['start', 'center', 'end', 'stretch'], default: 'stretch' },
      justify: { kind: 'enum', values: ['start', 'center', 'end', 'between'], default: 'start' }
    }
  },
  List: {
    props: {
      children: { kind: 'stringArray', required: true },
      ordered: { kind: 'boolean', default: false }
    }
  },
  Metric: {
    props: {
      label: { kind: 'string', required: true },
      value: { kind: 'bindingNumber', required: true },
      format: { kind: 'enum', values: ['number', 'currency', 'percent'], default: 'number' },
      delta: OPTIONAL_STRING
    }
  },
  Callout: {
    props: {
      text: { kind: 'string', required: true },
      tone: { kind: 'enum', values: ['info', 'warning', 'success', 'danger'], default: 'info' }
    }
  },
  Divider: {
    props: {
      orientation: { kind: 'enum', values: ['horizontal', 'vertical'], default: 'horizontal' }
    }
  },
  Tabs: {
    props: {
      tabs: { kind: 'tabs', required: true }
    }
  },
  Progress: {
    props: {
      value: { kind: 'bindingNumber', required: true },
      max: { kind: 'number', default: 100 },
      label: OPTIONAL_STRING
    }
  },
  Button: {
    props: {
      label: { kind: 'string', required: true },
      variant: { kind: 'enum', values: ['primary', 'secondary', 'ghost', 'danger'], default: 'secondary' },
      action: { kind: 'action' },
      disabled: { kind: 'boolean', default: false }
    }
  },
  TextField: {
    props: {
      label: { kind: 'string', required: true },
      value: { kind: 'bindingString', default: '' },
      placeholder: OPTIONAL_STRING,
      variant: { kind: 'enum', values: ['input', 'textarea'], default: 'input' },
      checks: { kind: 'checks' }
    }
  },
  CheckBox: {
    props: {
      label: { kind: 'string', required: true },
      value: { kind: 'bindingBoolean', default: false }
    }
  },
  ChoicePicker: {
    props: {
      label: { kind: 'string', required: true },
      options: { kind: 'options', required: true },
      value: { kind: 'bindingChoice' },
      multiple: { kind: 'boolean', default: false }
    }
  },
  Slider: {
    props: {
      label: { kind: 'string', required: true },
      min: { kind: 'number', default: 0 },
      max: { kind: 'number', default: 100 },
      step: { kind: 'number', default: 1 },
      value: { kind: 'bindingNumber', default: 0 }
    }
  }
};

/** Closed catalog normalization; unknown components fail inline, unknown props warn. */
export function normalizeComponent(component: string, rawProps: JsonObject): NormalizedComponent {
  const schema = Object.prototype.hasOwnProperty.call(CATALOG_SCHEMAS, component)
    ? CATALOG_SCHEMAS[component]
    : undefined;
  const warnings: string[] = [];
  if (!schema) {
    return {
      props: {},
      children: [],
      error: 'Unsupported widget',
      unsupported: true,
      warnings: []
    };
  }

  const props: JsonObject = Object.create(null) as JsonObject;
  let error: string | null = null;

  for (const [key, spec] of Object.entries(schema.props)) {
    const raw = rawProps[key];
    if (raw === undefined) {
      if (spec.default !== undefined) props[key] = clone(spec.default);
      else if (spec.required) error ??= `${component} is missing its "${key}".`;
      continue;
    }
    const result = normalizeValue(spec, raw, warnings, `${component}.${key}`);
    if (result.ok) props[key] = result.value;
    else {
      warnings.push(result.warning ?? `${component}.${key} was ignored.`);
      if (spec.default !== undefined) props[key] = clone(spec.default);
      else if (spec.required) error ??= `${component} has an invalid "${key}".`;
    }
  }

  for (const key of Object.keys(rawProps)) {
    if (!Object.prototype.hasOwnProperty.call(schema.props, key)) {
      warnings.push(`Unknown property "${key}" on ${component} was ignored.`);
    }
  }

  if (component === 'Chart' && !props.spec && !props.type && !props.title && !props.data) {
    error ??= 'Chart is missing its spec.';
  }
  if (['Button', 'TextField', 'CheckBox', 'ChoicePicker', 'Slider'].includes(component)
    && typeof props.label === 'string' && !props.label.trim()) {
    error ??= `${component} needs a non-empty label.`;
  }
  if (component === 'Slider' && typeof props.max === 'number' && typeof props.min === 'number' && props.max <= props.min) {
    error ??= 'Slider max must be greater than min.';
  }
  if (component === 'Progress' && typeof props.max === 'number' && props.max <= 0) {
    props.max = 100;
    warnings.push('Progress.max must be greater than zero; 100 was used.');
  }

  const children = component === 'Tabs' && Array.isArray(props.tabs)
    ? props.tabs
        .filter((tab): tab is JsonObject => isObject(tab) && typeof tab.child === 'string')
        .map(tab => tab.child as string)
    : Array.isArray(props.children)
      ? props.children.filter((id): id is string => typeof id === 'string')
      : typeof props.child === 'string'
        ? [props.child]
        : [];

  if (component === 'Card' && typeof props.child === 'string' && Array.isArray(props.children)) {
    for (const id of props.children) {
      if (typeof id === 'string' && !children.includes(id)) children.push(id);
    }
  }

  return { props, children, error, unsupported: false, warnings };
}

/** Build a chart spec object for M001 `ChartView`. */
export function chartSpecFromProps(props: JsonObject): string | null {
  const source = isObject(props.spec) ? { ...props.spec } : {};
  for (const key of ['version', 'type', 'title', 'subtitle', 'x', 'y', 'series', 'data', 'options']) {
    if (props[key] !== undefined) source[key] = props[key];
  }
  if (source.version === undefined) source.version = 1;
  if (!source.type && !source.title && !source.data) return null;
  const raw = JSON.stringify(source);
  return new TextEncoder().encode(raw).byteLength <= 64 * 1024 ? raw : null;
}

export function getWidgetAction(node: WidgetComponentNode): WidgetAction | null {
  const value = node.props.action;
  if (!isObject(value) || !isObject(value.event) || typeof value.event.name !== 'string') return null;
  return value as unknown as WidgetAction;
}
