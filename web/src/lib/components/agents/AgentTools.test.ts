import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';

vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return { ...actual, patchAgent: vi.fn(), toolsList: vi.fn() };
});

import * as api from '../../api';
import AgentTools from './AgentTools.svelte';
import type { AgentTreeNode, ToolRow } from '../../api';

function agent(toolsMode: string, tools: string[] = []): AgentTreeNode & { tools_mode: string; tools: string[] } {
  return { id: 'agent-1', tools_mode: toolsMode, tools } as unknown as AgentTreeNode & { tools_mode: string; tools: string[] };
}

const rows = [
  { id: 'web_search', name: 'Web search', available: true, effective: true },
  { id: 'workspace_exec', name: 'Workspace command', available: true, effective: true }
] as ToolRow[];
const policy = { tools: ['web_search'], removed: [{ id: 'workspace_exec', reason: 'not in parent effective set' }] };

beforeEach(() => {
  vi.mocked(api.patchAgent).mockReset().mockResolvedValue({} as never);
  vi.mocked(api.toolsList).mockReset().mockResolvedValue({ tools: rows } as never);
});
afterEach(cleanup);

describe('AgentTools', () => {
  it('shows effective tools and removals, then saves a restricted selection', async () => {
    const onchanged = vi.fn();
    const { container } = render(AgentTools, { props: { agent: agent('restricted', ['web_search']), policy, onchanged } });
    expect(await screen.findByText('Effective tools (1): web_search')).toBeTruthy();
    expect(container.textContent).toContain('not in parent effective set');
    await screen.findByRole('checkbox', { name: /workspace_exec/ });
    await fireEvent.click(screen.getByRole('checkbox', { name: /workspace_exec/ }));
    await fireEvent.click(screen.getByRole('button', { name: 'Save tool access' }));
    await waitFor(() => expect(api.patchAgent).toHaveBeenCalledWith('agent-1', {
      tools_mode: 'restricted', tools: ['web_search', 'workspace_exec']
    }));
    expect(onchanged).toHaveBeenCalledTimes(1);
  });

  it('saves inheritance without an explicit tool list', async () => {
    render(AgentTools, { props: { agent: agent('restricted', ['web_search']), policy, onchanged: vi.fn() } });
    await screen.findByRole('button', { name: 'Save tool access' });
    await fireEvent.change(screen.getByLabelText('Access mode'), { target: { value: 'inherit' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save tool access' }));
    await waitFor(() => expect(api.patchAgent).toHaveBeenCalledWith('agent-1', { tools_mode: 'inherit' }));
  });
});
