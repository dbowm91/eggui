import { describe, expect, it } from 'vitest';
import type { ToolRow } from './api';
import {
  TOOL_CATEGORY_ORDER,
  capabilityLabel,
  coreCount,
  effectiveCount,
  filterTools,
  groupByWire,
  groupTools,
  managedByLabel,
  managedByLink,
  overrideCount,
  surfaceLabel,
  tierLabel,
  toolNote,
  toolRowState
} from './tools-settings';

function tool(overrides: Partial<ToolRow> = {}): ToolRow {
  return {
    id: 'write_document',
    name: 'Write a document',
    description: 'Create a DOCX, XLSX, PPTX or Markdown document as an attachment.',
    category: 'documents',
    capability: 'write',
    surfaces: ['chat', 'scheduled', 'bot'],
    tier: 'discoverable',
    default_enabled: true,
    enabled: true,
    available: true,
    effective: true,
    unavailable_reason: null,
    managed_by: null,
    wire: overrides.id ?? 'write_document',
    action: null,
    ...overrides
  };
}

describe('groupByWire', () => {
  it('groups rows by the wire tool the provider sees, in row order', () => {
    const wires = groupByWire([
      tool({ id: 'browser_navigate', wire: 'browser', action: 'navigate' }),
      tool({ id: 'browser_click', wire: 'browser', action: 'click' }),
      tool({ id: 'web_search', wire: 'web_search', action: null })
    ]);
    expect(wires.map(wire => wire.wire)).toEqual(['browser', 'web_search']);
    expect(wires[0].tools.map(row => row.action)).toEqual(['navigate', 'click']);
    expect(wires[1].tools.map(row => row.action)).toEqual([null]);
  });
});

const webSearch = tool({
  id: 'web_search',
  name: 'Web search',
  description: 'Search the web.',
  category: 'search',
  capability: 'network',
  surfaces: ['chat', 'scheduled', 'bot', 'deep_research'],
  managed_by: 'web_search_enabled'
});
const workspaceExec = tool({
  id: 'workspace_exec',
  name: 'Run a workspace command',
  description: 'Run one bounded command in the workspace VM.',
  category: 'workspace',
  capability: 'execute',
  effective: false,
  unavailable_reason: 'This conversation has no coding workspace.'
});
const mcp = tool({
  id: 'mcp',
  name: 'MCP tools',
  description: 'Tools from owner-added MCP servers.',
  category: 'mcp',
  capability: 'egress',
  default_enabled: false,
  enabled: false,
  available: false,
  effective: false,
  unavailable_reason: 'Waiting for Integration M015 (ADR-0023).'
});

describe('tool catalog groups', () => {
  it('orders groups by the catalog and drops empty categories', () => {
    const groups = groupTools([workspaceExec, webSearch, tool()]);
    expect(groups.map(group => group.category)).toEqual(['search', 'documents', 'workspace']);
    expect(groups[0].label).toBe('Search');
    expect(groups[1].tools.map(row => row.id)).toEqual(['write_document']);
    expect(TOOL_CATEGORY_ORDER).toContain('mcp');
  });

  it('filters on the id, name, description and category label', () => {
    const all = [webSearch, tool(), workspaceExec, mcp];
    expect(filterTools(all, '')).toHaveLength(4);
    expect(filterTools(all, '  ')).toHaveLength(4);
    expect(filterTools(all, 'docx').map(row => row.id)).toEqual(['write_document']);
    expect(filterTools(all, 'workspace').map(row => row.id)).toEqual(['workspace_exec']);
    expect(filterTools(all, 'MCP').map(row => row.id)).toEqual(['mcp']);
    expect(filterTools(all, 'nothing')).toEqual([]);
  });

  it('counts the effective set and the owner overrides separately', () => {
    expect(effectiveCount([webSearch, tool(), workspaceExec])).toBe(2);
    expect(overrideCount([webSearch, tool(), mcp])).toBe(0);
    expect(overrideCount([tool({ enabled: false }), mcp])).toBe(1);
  });
});

describe('tool row presentation', () => {
  it('labels capabilities and surfaces', () => {
    expect(capabilityLabel('execute')).toBe('Execute');
    expect(surfaceLabel('deep_research')).toBe('Deep research');
    expect(surfaceLabel('agent')).toBe('Agent');
    expect(managedByLabel('web_search_enabled')).toBe('Web search');
    expect(managedByLabel('memory_enabled')).toBe('Memory');
    expect(managedByLabel('coding_enabled')).toBe('Coding');
    expect(managedByLabel('attachment_tools_enabled')).toBe('Attachment file tools');
    expect(managedByLabel('something_else')).toBe('something_else');
    expect(managedByLink('web_search_enabled')).toBe('#/settings');
  });

  it('says whether a new chat is given the tool or has to ask for it', () => {
    // Tools M007: the tier is what the row reports, and the two words are the
    // page's own — a run's first round carries every core tool and nothing else.
    expect(tierLabel('core')).toBe('core');
    expect(tierLabel('discoverable')).toBe('on request');
    expect(
      coreCount([
        tool({ tier: 'core' }),
        tool({ tier: 'core', id: 'ask_question' }),
        tool({ tier: 'discoverable' }),
        // A core tool the owner switched off is not given to the run.
        tool({ tier: 'core', enabled: false, effective: false })
      ])
    ).toBe(2);
  });

  it('distinguishes active, off, inactive, pending and managed rows', () => {
    expect(toolRowState(tool())).toBe('active');
    expect(toolRowState(tool({ enabled: false }))).toBe('off');
    expect(toolRowState(workspaceExec)).toBe('inactive');
    expect(toolRowState(mcp)).toBe('pending');
    expect(toolRowState(webSearch)).toBe('managed');
  });

  it('explains a pending or inactive row and stays quiet otherwise', () => {
    expect(toolNote(mcp)).toContain('Unavailable:');
    expect(toolNote(mcp)).toContain('M015');
    expect(toolNote(workspaceExec)).toContain('Not active in a new chat:');
    expect(toolNote(webSearch)).toBe('');
    expect(toolNote(tool())).toBe('');
    expect(toolNote(tool({ enabled: false }))).toBe('');
  });
});
