import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, waitFor } from '@testing-library/svelte';

vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return {
    ...actual,
    toolsList: vi.fn(),
    updateTool: vi.fn(),
    resetTools: vi.fn()
  };
});

import * as api from '../../api';
import type { ToolList, ToolRow } from '../../api';
import { ToolsState } from '../../tools-state.svelte';
import ToolsSettings from './ToolsSettings.svelte';

afterEach(() => cleanup());

function row(overrides: Partial<ToolRow> = {}): ToolRow {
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

const webSearch = row({
  id: 'web_search',
  name: 'Web search',
  description: 'Search the web.',
  category: 'search',
  capability: 'network',
  surfaces: ['chat', 'scheduled', 'bot', 'deep_research'],
  managed_by: 'web_search_enabled'
});
const workspaceExec = row({
  id: 'workspace_exec',
  name: 'Run a workspace command',
  description: 'Run one bounded command in the workspace VM.',
  category: 'workspace',
  capability: 'execute',
  effective: false,
  unavailable_reason: 'This conversation has no coding workspace.'
});
const mcp = row({
  id: 'mcp',
  name: 'MCP tools',
  description: 'Tools from owner-added MCP servers.',
  category: 'mcp',
  capability: 'egress',
  default_enabled: false,
  enabled: false,
  available: false,
  effective: false,
  unavailable_reason: 'No MCP tool is approved.'
});
const browser = row({
  id: 'browser',
  name: 'Browser tools',
  description: 'Accessibility-first browser automation.',
  category: 'browser',
  capability: 'egress',
  surfaces: ['chat'],
  default_enabled: false,
  enabled: false,
  available: false,
  effective: false,
  unavailable_reason: 'The browser is not available. Turn it on in Settings and install Chrome, Chromium, Edge or Brave.'
});

function list(tools: ToolRow[]): ToolList {
  return {
    tools,
    effective: tools.filter(tool => tool.effective).length,
    overrides: tools.filter(tool => tool.enabled !== tool.default_enabled).length,
    mcp: { available: false, enabled: false, servers: [] },
    surface: { definition_bytes: 0, soft_bytes: 96 * 1024, hard_bytes: 512 * 1024 }
  };
}

const toolsList = vi.mocked(api.toolsList);
const updateTool = vi.mocked(api.updateTool);
const resetTools = vi.mocked(api.resetTools);

async function mount(tools: ToolRow[]) {
  toolsList.mockResolvedValue(list(tools));
  const store = new ToolsState();
  const view = render(ToolsSettings, { props: { store } });
  await waitFor(() => expect(store.loaded).toBe(true));
  return { store, ...view };
}

describe('ToolsSettings', () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('opens the catalog closed and lists every category with its count', async () => {
    const { getByRole, getByText, container } = await mount([webSearch, row(), workspaceExec, mcp]);
    expect(getByText('Tool categories')).toBeTruthy();
    expect(getByText(/The catalog is closed by default/)).toBeTruthy();
    expect(getByRole('button', { name: 'Search (1 tool)' })).toBeTruthy();
    expect(getByRole('button', { name: 'Documents (1 tool)' })).toBeTruthy();
    expect(getByRole('button', { name: 'Workspace (1 tool)' })).toBeTruthy();
    expect(getByRole('button', { name: 'MCP (1 tool)' })).toBeTruthy();
    // Deferred, not removed: every row is still in the DOM, and every closed
    // group is hidden rather than absent.
    expect(container.querySelectorAll('.tools-row')).toHaveLength(4);
    expect(container.querySelectorAll('.tools-group[hidden]')).toHaveLength(4);
  });

  it('reveals the rows of a chosen category and defers the other groups', async () => {
    const { getByRole, container } = await mount([webSearch, row(), workspaceExec, mcp]);
    const documents = getByRole('button', { name: 'Documents (1 tool)' });
    expect(documents.getAttribute('aria-expanded')).toBe('false');
    await fireEvent.click(documents);
    expect(documents.getAttribute('aria-expanded')).toBe('true');
    expect(container.querySelector('#tools-group-documents')?.hasAttribute('hidden')).toBe(false);
    expect(container.querySelector('#tools-group-search')?.hasAttribute('hidden')).toBe(true);
    expect(container.querySelectorAll('.tools-row')).toHaveLength(4);
    // The same control closes the group again.
    await fireEvent.click(documents);
    expect(documents.getAttribute('aria-expanded')).toBe('false');
    expect(container.querySelector('#tools-group-documents')?.hasAttribute('hidden')).toBe(true);
  });

  it('shows the rows a query matched and drops the groups with no match', async () => {
    const { getByPlaceholderText, getByText, queryByText, container } = await mount([webSearch, row(), workspaceExec, mcp]);
    const search = getByPlaceholderText('Filter by name, id or category');
    await fireEvent.input(search, { target: { value: 'docx' } });
    expect(getByText('Write a document')).toBeTruthy();
    expect(queryByText('Web search')).toBeNull();
    expect(container.querySelector('#tools-group-documents')?.hasAttribute('hidden')).toBe(false);
    expect(container.querySelector('#tools-group-search')).toBeNull();
  });

  it('groups rows by category and shows the effective count and next-run rule', async () => {
    const { getByText, getByRole } = await mount([webSearch, row(), workspaceExec, mcp]);
    expect(getByRole('button', { name: 'Search (1 tool)' })).toBeTruthy();
    expect(getByRole('button', { name: 'Documents (1 tool)' })).toBeTruthy();
    expect(getByRole('button', { name: 'Workspace (1 tool)' })).toBeTruthy();
    expect(getByRole('button', { name: 'MCP (1 tool)' })).toBeTruthy();
    expect(getByText('2 of 4 active for a new chat')).toBeTruthy();
    expect(getByText(/Changes apply to the next run/)).toBeTruthy();
    expect(getByText('Write a document')).toBeTruthy();
  });

  it('renders capability and surface badges and the unavailable reason', async () => {
    const { getByText, container } = await mount([browser]);
    const badges = Array.from(container.querySelectorAll('.tools-row .badge')).map(node => node.textContent?.trim());
    // The tier comes first, so a row says whether a new chat is
    // given the tool or has to ask for it before it says anything else.
    expect(badges).toEqual(['on request', 'Egress', 'Chat']);
    expect(getByText(/Unavailable: The browser is not available\./)).toBeTruthy();
    const toggle = container.querySelector('input[type="checkbox"]') as HTMLInputElement;
    expect(toggle.disabled).toBe(true);
  });

  it('links a managed row to the coarse switch instead of duplicating it', async () => {
    const { getByRole, container } = await mount([webSearch]);
    await fireEvent.click(getByRole('button', { name: 'Search (1 tool)' }));
    const link = getByRole('link', { name: 'Managed by Web search' });
    expect(link.getAttribute('href')).toBe('#/settings');
    expect(container.querySelector('input[type="checkbox"]')).toBeNull();
  });

  it('filters by the search box and explains an empty result', async () => {
    const { getByPlaceholderText, getByText, queryByText } = await mount([webSearch, row()]);
    const search = getByPlaceholderText('Filter by name, id or category');
    await fireEvent.input(search, { target: { value: 'docx' } });
    expect(getByText('Write a document')).toBeTruthy();
    expect(queryByText('Web search')).toBeNull();
    await fireEvent.input(search, { target: { value: 'nothing at all' } });
    expect(getByText('No tool matches “nothing at all”.')).toBeTruthy();
  });

  it('toggles optimistically and reports the new effective count', async () => {
    const before = row();
    let resolve!: (value: ToolRow) => void;
    updateTool.mockReturnValue(new Promise<ToolRow>(done => { resolve = done; }));
    const { getByLabelText, getByText, getByRole } = await mount([before]);
    await fireEvent.click(getByRole('button', { name: 'Documents (1 tool)' }));
    await fireEvent.click(getByLabelText('Enable Write a document'));
    expect(updateTool).toHaveBeenCalledWith('write_document', false);
    resolve({ ...before, enabled: false, effective: false });
    await waitFor(() => expect(getByText('0 of 1 active for a new chat')).toBeTruthy());
  });

  it('resets to defaults when the owner has changed something', async () => {
    const changed = row({ enabled: false, effective: false });
    resetTools.mockResolvedValue(list([row()]));
    const { getByRole, getByText } = await mount([changed]);
    const reset = getByRole('button', { name: /Reset to defaults/ });
    expect(reset.hasAttribute('disabled')).toBe(false);
    await fireEvent.click(reset);
    await waitFor(() => expect(resetTools).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(getByText('1 of 1 active for a new chat')).toBeTruthy());
  });

  // The MCP server manager moved to ToolsExtensions.svelte, and
  // with it the explanation for a build that carries no MCP. Its own test
  // file covers it.
});
