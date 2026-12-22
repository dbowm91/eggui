import type { PluginCallResult, PluginSummary, PluginTool, PluginToolAnnotations, WidgetPart } from './api';

/** Maximum plugin widgets rendered in one message (matches the server cap). */
export const MAX_MESSAGE_WIDGETS = 4;
export const MAX_WIDGET_ID_CHARS = 200;
export const MAX_WIDGET_TOOL_NAME_CHARS = 128;
export const MAX_WIDGET_RESOURCE_URI_CHARS = 2_048;
export const MAX_WIDGET_CONTENT_TEXT_CHARS = 64 * 1024;
export const MAX_WIDGET_JSON_PREVIEW_CHARS = 1_200;
export const MIN_WIDGET_HEIGHT = 120;
export const MAX_WIDGET_HEIGHT = 1200;
export const DEFAULT_WIDGET_HEIGHT = 240;
/** Fallback retry delay when a busy sandbox response carries no hint. */
export const SANDBOX_BUSY_RETRY_MS = 2000;

const pluginIdPattern = /^[a-z0-9_-]{1,64}$/;
const widgetIdPattern = /^[A-Za-z0-9_.:-]{1,200}$/;
const pluginDomainPattern = /^[a-z0-9.-]{1,255}$/;
const destructivePattern = /(delete|remove|destroy|write|send|update|create|drop|reset|execute|post|put|patch|run)/i;
const secretKeyPattern = /(token|secret|password|api[-_]?key|authorization|credential|cookie)/i;

function asRecord(value: unknown): Record<string, unknown> | null {
  return value !== null && typeof value === 'object' && !Array.isArray(value)
    ? value as Record<string, unknown>
    : null;
}

function boundedText(value: unknown, limit: number): string {
  if (typeof value !== 'string') return '';
  const text = Array.from(value);
  return text.length > limit ? text.slice(0, limit).join('') : value;
}

function parseJson(value: unknown): unknown {
  if (value === null || value === undefined) return null;
  return value;
}

/**
 * True when a tool name/description looks consequential. A declared annotation
 * wins over the heuristic: `destructiveHint: true` is always destructive, and
 * `readOnlyHint: true` is never destructive. `destructiveHint: false` does not
 * prove safety, so the name/description heuristic still applies. When the
 * discovery lookup itself failed (`hintsKnown` false), unknown is treated as
 * consequential so a destructive call is never silently remembered.
 */
export function isDestructiveTool(
  name: string,
  description = '',
  annotations?: PluginToolAnnotations | null,
  hintsKnown = true
): boolean {
  if (annotations?.destructiveHint === true) return true;
  if (annotations?.readOnlyHint === true) return false;
  if (!hintsKnown) return true;
  return destructivePattern.test(`${name} ${description}`);
}

/** Effective safety label for the consent dialog; destructive wins. */
export function toolSafetyLabel(destructive: boolean, readOnly: boolean): string {
  if (destructive) return 'Consequential';
  if (readOnly) return 'Read-only';
  return 'Not declared read-only';
}

/** Bounded multi-line consent copy; the dialog itself only renders text. */
export function consentMessage(options: {
  pluginName: string;
  tool: string;
  label: string;
  domains: string[];
  preview: string;
  destructive: boolean;
}): string {
  const scope = options.destructive
    ? 'Scope: this call is allowed once. Consequential calls are never remembered for the chat.'
    : 'Scope: “Allow once” runs this call only. “Allow in this chat” remembers it for this conversation until you switch chats.';
  const lines = [
    `The “${boundedText(options.pluginName, 120)}” widget wants to call “${boundedText(options.tool, 128)}”.`,
    `Safety: ${options.label}.`,
    `Declared network domains: ${boundedText(pluginDomainsSummary(options.domains), 400)}.`,
    scope,
    '',
    'Arguments:',
    options.preview
  ];
  return boundedText(lines.join('\n'), 2_600);
}

/** Normalize the server's camelCase or snake_case CSP domain lists. */
export function readDomainList(source: unknown, ...keys: string[]): string[] {
  const record = asRecord(source);
  if (!record) return [];
  for (const key of keys) {
    const value = record[key];
    if (!Array.isArray(value)) continue;
    const domains: string[] = [];
    for (const item of value) {
      if (typeof item !== 'string' || !item || item.length > 256) continue;
      if (!domains.includes(item)) domains.push(item);
      if (domains.length >= 16) break;
    }
    return domains;
  }
  return [];
}

/** Declared network origins across a plugin's tools, for consent copy. */
export function pluginDomains(tools: PluginTool[]): string[] {
  const domains: string[] = [];
  for (const tool of tools) {
    const csp = tool.ui?.csp;
    for (const domain of [
      ...readDomainList(csp, 'connect_domains', 'connectDomains'),
      ...readDomainList(csp, 'resource_domains', 'resourceDomains'),
      ...readDomainList(csp, 'frame_domains', 'frameDomains')
    ]) {
      if (!domains.includes(domain)) domains.push(domain);
      if (domains.length >= 16) break;
    }
  }
  return domains;
}

export function pluginDomainsSummary(domains: string[]): string {
  if (!domains.length) return 'No declared network domains';
  return domains.join(', ');
}

/** Lowercase slug for the required plugin id; editable by the owner. */
export function derivePluginId(name: string): string {
  const slug = name
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 64);
  return slug || 'plugin';
}

export function validPluginId(id: string): boolean {
  return pluginIdPattern.test(id);
}

/**
 * True for the loopback hosts where the widget sandbox origin can exist. The
 * sandbox listener binds `127.0.0.1`, so a page opened from a LAN address can
 * never reach it. `location.hostname` reports an IPv6 literal with brackets, so
 * both spellings are accepted.
 */
export function isLoopbackHost(hostname: string): boolean {
  const host = hostname.trim().toLowerCase();
  return host === '127.0.0.1' || host === '::1' || host === '[::1]' || host === 'localhost';
}

/**
 * The discovery-time domain hint rule, reused for display. The header may show
 * a bare lowercase host only; a URL, path, port, or uppercase name is dropped
 * rather than rendered.
 */
export function validPluginDomain(domain: string): boolean {
  return pluginDomainPattern.test(domain)
    && !domain.startsWith('.')
    && !domain.endsWith('.')
    && !domain.includes('..');
}

/** Convert `["clipboardWrite"]` into the `McpUiResourcePermissions` shape. */
export function permissionsToObject(permissions: string[]): Record<string, Record<string, never>> {
  const result: Record<string, Record<string, never>> = {};
  for (const permission of permissions) {
    if (permission === 'camera' || permission === 'microphone' || permission === 'geolocation' || permission === 'clipboardWrite') {
      result[permission] = {};
    }
  }
  return result;
}

/** Redacted, bounded JSON preview for consent dialogs. */
export function boundedJsonPreview(value: unknown, limit = MAX_WIDGET_JSON_PREVIEW_CHARS): string {
  let text = '';
  try {
    text = JSON.stringify(redactSecrets(value), null, 2) ?? '';
  } catch {
    text = '(unreadable arguments)';
  }
  const chars = Array.from(text);
  if (chars.length > limit) return `${chars.slice(0, limit).join('')}\n… (truncated)`;
  return text || '(no arguments)';
}

function redactSecrets(value: unknown, depth = 0): unknown {
  if (depth > 6) return '[depth]';
  if (Array.isArray(value)) return value.slice(0, 64).map(item => redactSecrets(item, depth + 1));
  const record = asRecord(value);
  if (!record) return typeof value === 'string' ? boundedText(value, 2_000) : value;
  const result: Record<string, unknown> = {};
  let keys = 0;
  for (const [key, item] of Object.entries(record)) {
    if (keys >= 64) break;
    keys += 1;
    result[key] = secretKeyPattern.test(key) ? '[redacted]' : redactSecrets(item, depth + 1);
  }
  return result;
}

function parseWidgetPart(value: unknown): WidgetPart | null {
  const part = asRecord(value);
  if (!part || part.type !== 'widget') return null;
  const widgetId = boundedText(part.widget_id, MAX_WIDGET_ID_CHARS);
  const pluginId = boundedText(part.plugin_id, 64);
  const resourceUri = boundedText(part.resource_uri, MAX_WIDGET_RESOURCE_URI_CHARS);
  if (!widgetId || !widgetIdPattern.test(widgetId)) return null;
  if (!pluginIdPattern.test(pluginId)) return null;
  if (!resourceUri.startsWith('ui://')) return null;
  const toolName = boundedText(part.tool_name, MAX_WIDGET_TOOL_NAME_CHARS);
  if (!toolName) return null;
  const toolCallId = boundedText(part.tool_call_id, MAX_WIDGET_ID_CHARS);
  const input = asRecord(part.input) ?? {};
  const contentText = boundedText(part.content_text, MAX_WIDGET_CONTENT_TEXT_CHARS);
  const meta = asRecord(part.meta) ?? {};
  const uiMetaRecord = asRecord(part.ui_meta);
  const uiMeta: WidgetPart['ui_meta'] = {};
  if (uiMetaRecord) {
    if (typeof uiMetaRecord.prefers_border === 'boolean') uiMeta.prefers_border = uiMetaRecord.prefers_border;
    const domain = boundedText(uiMetaRecord.domain, 256);
    if (domain) uiMeta.domain = domain;
    if (uiMetaRecord.csp && typeof uiMetaRecord.csp === 'object') uiMeta.csp = uiMetaRecord.csp as WidgetPart['ui_meta']['csp'];
  }
  return {
    type: 'widget',
    widget_id: widgetId,
    plugin_id: pluginId,
    resource_uri: resourceUri,
    tool_call_id: toolCallId,
    tool_name: toolName,
    input,
    content_text: contentText,
    structured_content: parseJson(part.structured_content),
    meta,
    ui_meta: uiMeta
  };
}

/** Extract the bounded `widget` parts from a stored message. Malformed parts are dropped. */
export function parseWidgetParts(contentJson: string): WidgetPart[] {
  let parsed: unknown;
  try {
    parsed = JSON.parse(contentJson) as unknown;
  } catch {
    return [];
  }
  if (!Array.isArray(parsed)) return [];
  const widgets: WidgetPart[] = [];
  for (const candidate of parsed) {
    if (!asRecord(candidate) || (candidate as { type?: unknown }).type !== 'widget') continue;
    const widget = parseWidgetPart(candidate);
    if (!widget) continue;
    widgets.push(widget);
    if (widgets.length >= MAX_MESSAGE_WIDGETS) break;
  }
  return widgets;
}

/** Build a live widget from a `widget_ready` run event. */
export function liveWidgetPart(event: Record<string, unknown>): WidgetPart | null {
  return parseWidgetPart({ ...event, type: 'widget' });
}

/** The `CallToolResult` an AppBridge view expects for a widget tool call. */
export function bridgeToolResult(result: PluginCallResult): PluginCallResult {
  const content = Array.isArray(result.content)
    ? result.content
      .filter((item): item is { type: 'text'; text: string } => Boolean(item) && item.type === 'text' && typeof item.text === 'string')
      .slice(0, 8)
      .map(item => ({ type: 'text' as const, text: boundedText(item.text, MAX_WIDGET_CONTENT_TEXT_CHARS) }))
    : [];
  return {
    content,
    structuredContent: asRecord(result.structuredContent) ?? undefined,
    _meta: asRecord(result._meta) ?? undefined,
    isError: result.isError === true
  };
}

/** Rows for the readable fallback table, bounded and prototype-free. */
export function fallbackTable(value: unknown): { columns: string[]; rows: string[][] } | null {
  const direct = Array.isArray(value) ? value : null;
  const record = asRecord(value);
  const nested = record?.rows;
  const source = direct ?? (Array.isArray(nested) ? nested : record ? [record] : null);
  if (!source) return null;
  const columns: string[] = [];
  for (const candidate of source.slice(0, 20)) {
    const row = asRecord(candidate);
    if (!row) continue;
    for (const key of Object.keys(row)) {
      if (!columns.includes(key)) columns.push(key);
      if (columns.length >= 8) break;
    }
  }
  if (!columns.length) return null;
  const rows: string[][] = [];
  for (const candidate of source.slice(0, 20)) {
    const row = asRecord(candidate);
    if (!row) continue;
    rows.push(columns.map(column => {
      const cell = row[column];
      if (cell === null || cell === undefined) return '';
      if (typeof cell === 'object') {
        try {
          return boundedText(JSON.stringify(cell), 200);
        } catch {
          return '';
        }
      }
      return boundedText(String(cell), 200);
    }));
  }
  return rows.length ? { columns, rows } : null;
}

/** Plugin label used by the widget chrome; never empty. */
export function pluginLabel(plugin: PluginSummary | undefined, pluginId: string): string {
  const name = plugin?.name?.trim();
  return name || pluginId;
}
