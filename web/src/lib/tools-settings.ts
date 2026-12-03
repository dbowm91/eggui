// Tools M001: presentation helpers for Settings → Tools. Grouping, filtering
// and labels live here so they are testable without a browser or a server.

import type { ToolCapabilityName, ToolCategoryName, ToolRow, ToolSurfaceName } from './api';

export const TOOL_CATEGORY_ORDER: ToolCategoryName[] = [
  'search',
  'attachments',
  'memory',
  'scheduling',
  'bots',
  'coding',
  'documents',
  'workspace',
  'browser',
  'mcp',
  'plugins',
  'questions'
];

export const TOOL_CATEGORY_LABELS: Record<ToolCategoryName, string> = {
  search: 'Search',
  attachments: 'Attachments',
  memory: 'Memory',
  scheduling: 'Scheduling',
  bots: 'Bots',
  coding: 'Coding',
  documents: 'Documents',
  workspace: 'Workspace',
  browser: 'Browser',
  mcp: 'MCP',
  plugins: 'Plugins',
  questions: 'Questions'
};

const CAPABILITY_LABELS: Record<ToolCapabilityName, string> = {
  read: 'Read',
  write: 'Write',
  execute: 'Execute',
  network: 'Network',
  egress: 'Egress'
};

const SURFACE_LABELS: Record<ToolSurfaceName, string> = {
  chat: 'Chat',
  scheduled: 'Scheduled',
  bot: 'Bot',
  deep_research: 'Deep research',
  agent: 'Agent'
};

const MANAGED_BY_LABELS: Record<string, string> = {
  web_search_enabled: 'Web search',
  memory_enabled: 'Memory',
  coding_enabled: 'Coding',
  attachment_tools_enabled: 'Attachment file tools'
};

export type ToolGroup = {
  category: ToolCategoryName;
  label: string;
  tools: ToolRow[];
};

/** One group per non-empty category, in the catalog's category order. */
export function groupTools(tools: ToolRow[]): ToolGroup[] {
  return TOOL_CATEGORY_ORDER.flatMap(category => {
    const group = tools.filter(tool => tool.category === category);
    return group.length
      ? [{ category, label: TOOL_CATEGORY_LABELS[category], tools: group }]
      : [];
  });
}

export type ToolWire = {
  /** The provider-facing tool name, e.g. `browser`. */
  wire: string;
  tools: ToolRow[];
};

/**
 * Tools M006: split one category's rows into the wire tools the provider is
 * actually told about, preserving row order. One wire with several rows is one
 * definition with several actions; one wire with one row is its own tool.
 */
export function groupByWire(tools: ToolRow[]): ToolWire[] {
  const order: string[] = [];
  const byWire = new Map<string, ToolRow[]>();
  for (const tool of tools) {
    const wire = tool.wire || tool.id;
    const rows = byWire.get(wire);
    if (rows) rows.push(tool);
    else {
      byWire.set(wire, [tool]);
      order.push(wire);
    }
  }
  return order.map(wire => ({ wire, tools: byWire.get(wire) ?? [] }));
}

/** Case-insensitive match over the id, name, description and category. */
export function filterTools(tools: ToolRow[], query: string): ToolRow[] {
  const needle = query.trim().toLowerCase();
  if (!needle) return tools;
  return tools.filter(tool =>
    `${tool.id} ${tool.name} ${tool.description} ${TOOL_CATEGORY_LABELS[tool.category] ?? tool.category}`
      .toLowerCase()
      .includes(needle)
  );
}

/** The number of tools that would actually reach a new ordinary chat. */
export function effectiveCount(tools: ToolRow[]): number {
  return tools.filter(tool => tool.effective).length;
}

/**
 * Tools M007: what a run starts with, in the page's own words. `core` is sent
 * with the first round; everything else is loaded on request.
 */
export function tierLabel(tier: ToolRow['tier']): string {
  return tier === 'core' ? 'core' : 'on request';
}

/**
 * Tools M007: the rows a new chat is given without asking — core, enabled and
 * effective on that surface. The page counts rows; the surface line beside it
 * counts the definitions those rows build, which is smaller when actions share
 * a wire.
 */
export function coreCount(tools: ToolRow[]): number {
  return tools.filter(tool => tool.tier === 'core' && tool.effective).length;
}

/** How many rows the owner has changed away from their catalog default. */
export function overrideCount(tools: ToolRow[]): number {
  return tools.filter(tool => tool.enabled !== tool.default_enabled).length;
}

export function capabilityLabel(capability: ToolCapabilityName): string {
  return CAPABILITY_LABELS[capability] ?? capability;
}

export function surfaceLabel(surface: ToolSurfaceName): string {
  return SURFACE_LABELS[surface] ?? surface;
}

export function managedByLabel(key: string): string {
  return MANAGED_BY_LABELS[key] ?? key;
}

/** Where a "managed elsewhere" link goes: the coarse switch lives on Settings. */
export function managedByLink(_key: string): string {
  return '#/settings';
}

/**
 * The row's state for the toggle area. `managed` rows have no toggle, `pending`
 * rows are not in this build, and `inactive` rows are on but a hard rule keeps
 * them out of a new chat.
 */
export type ToolRowState = 'active' | 'off' | 'inactive' | 'pending' | 'managed';

export function toolRowState(tool: ToolRow): ToolRowState {
  if (tool.managed_by) return 'managed';
  if (!tool.available) return 'pending';
  if (!tool.enabled) return 'off';
  return tool.effective ? 'active' : 'inactive';
}

/** The one-line note under a row, if it has one. */
export function toolNote(tool: ToolRow): string {
  const state = toolRowState(tool);
  if (state === 'pending') return `Unavailable: ${tool.unavailable_reason ?? 'not built in this version.'}`;
  if (state === 'inactive' && tool.unavailable_reason) return `Not active in a new chat: ${tool.unavailable_reason}`;
  // A managed row's link already names the coarse switch.
  return '';
}
