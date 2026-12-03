import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('./api', async importOriginal => {
  const actual = await importOriginal<typeof import('./api')>();
  return {
    ...actual,
    toolsList: vi.fn(),
    updateTool: vi.fn(),
    resetTools: vi.fn()
  };
});

import * as api from './api';
import type { ToolList, ToolRow } from './api';
import { ToolsState } from './tools-state.svelte';

function row(overrides: Partial<ToolRow> = {}): ToolRow {
  return {
    id: 'write_document',
    name: 'Write a document',
    description: 'Create a document.',
    category: 'documents',
    capability: 'write',
    surfaces: ['chat'],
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

describe('ToolsState', () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('loads the list and mirrors the server summary', async () => {
    toolsList.mockResolvedValue(list([
      row(),
      row({ id: 'read_attachment', name: 'Read an attachment', category: 'attachments' }),
      row({ id: 'workspace_exec', name: 'Run a workspace command', effective: false })
    ]));
    const state = new ToolsState();
    await state.load();
    expect(state.loaded).toBe(true);
    expect(state.tools).toHaveLength(3);
    expect(state.effective).toBe(2);
    expect(state.overrides).toBe(0);
    expect(state.mcpAvailable).toBe(false);
  });

  it('records a load failure without throwing', async () => {
    toolsList.mockRejectedValue(new api.ApiRequestError(500, 'store_error', 'The tool list failed.'));
    const state = new ToolsState();
    await state.load();
    expect(state.loaded).toBe(false);
    expect(state.error).toBe('The tool list failed.');
  });

  it('toggles optimistically and adopts the server row', async () => {
    const before = row();
    const state = new ToolsState();
    toolsList.mockResolvedValue(list([before]));
    await state.load();

    let resolve!: (value: ToolRow) => void;
    updateTool.mockReturnValue(new Promise<ToolRow>(done => { resolve = done; }));
    const pending = state.toggle(before, false);
    // The switch moves before the request finishes.
    expect(state.tools[0].enabled).toBe(false);
    expect(state.busy).toBe('write_document');
    resolve({ ...before, enabled: false, effective: false });
    await pending;
    expect(state.tools[0].enabled).toBe(false);
    expect(state.tools[0].effective).toBe(false);
    expect(state.effective).toBe(0);
    expect(state.overrides).toBe(1);
    expect(state.busy).toBe('');
  });

  it('rolls back a failed toggle and keeps the error', async () => {
    const before = row();
    const state = new ToolsState();
    toolsList.mockResolvedValue(list([before]));
    await state.load();
    updateTool.mockRejectedValue(new api.ApiRequestError(500, 'store_error', 'Could not save.'));
    await state.toggle(before, false);
    expect(state.tools[0].enabled).toBe(true);
    expect(state.effective).toBe(1);
    expect(state.error).toBe('Could not save.');
    expect(state.busy).toBe('');
  });

  it('ignores a second write while one is in flight', async () => {
    const before = row();
    const state = new ToolsState();
    toolsList.mockResolvedValue(list([before]));
    await state.load();
    let resolve!: (value: ToolRow) => void;
    updateTool.mockReturnValue(new Promise<ToolRow>(done => { resolve = done; }));
    const pending = state.toggle(before, false);
    await state.toggle(before, true);
    expect(updateTool).toHaveBeenCalledTimes(1);
    resolve({ ...before, enabled: false, effective: false });
    await pending;
  });

  it('resets to the server defaults', async () => {
    const state = new ToolsState();
    toolsList.mockResolvedValue(list([row({ enabled: false, effective: false })]));
    await state.load();
    expect(state.overrides).toBe(1);
    resetTools.mockResolvedValue(list([row()]));
    await state.reset();
    expect(resetTools).toHaveBeenCalledTimes(1);
    expect(state.tools[0].enabled).toBe(true);
    expect(state.effective).toBe(1);
    expect(state.overrides).toBe(0);
    expect(state.busy).toBe('');
  });
});
