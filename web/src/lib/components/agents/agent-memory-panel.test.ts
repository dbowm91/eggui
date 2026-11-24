import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, within } from '@testing-library/svelte';

vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return {
    ...actual,
    getAgentMemory: vi.fn(),
    getAgentPlaybooks: vi.fn()
  };
});

import AgentMemoryPanel from './AgentMemoryPanel.svelte';
import * as api from '../../api';
import type { AgentMemoryBundle, AgentPlaybook } from '../../api';

function agentMemory(): AgentMemoryBundle {
  return {
    agent_id: 'agent-1',
    folder_id: 'folder-1',
    lifetime: 'persistent',
    state: 'active',
    read_only: false,
    memories: [],
    episodes: [],
    nodes: []
  };
}

function playbook(id: string, name: string, status: string): AgentPlaybook {
  return {
    id,
    agent_id: 'agent-1',
    folder_id: 'folder-1',
    name,
    goal: 'Complete a verified recurring task.',
    preconditions: ['The task matches this procedure.'],
    steps: ['Check the stored result.'],
    evidence: [{ kind: 'task_result', id: 'task-1' }],
    version: 1,
    status,
    success_count: 1,
    failure_count: 0,
    last_verified_at_ms: 1,
    superseded_by: null,
    replay_result: { admitted: true },
    created_at_ms: 1,
    updated_at_ms: 1
  };
}

beforeEach(() => {
  vi.mocked(api.getAgentMemory).mockResolvedValue(agentMemory());
  vi.mocked(api.getAgentPlaybooks).mockResolvedValue([
    playbook('active-1', 'Active procedure', 'active'),
    playbook('draft-1', 'Draft procedure', 'draft'),
    playbook('retired-1', 'Retired procedure', 'retired')
  ]);
});

afterEach(() => cleanup());

describe('AgentMemoryPanel playbooks', () => {
  it('shows drafts as unavailable, filters retired history, and stays read-only', async () => {
    render(AgentMemoryPanel, { props: { agentId: 'agent-1', viewerAgentId: 'root-1' } });

    const panel = screen.getByRole('region', { name: 'Agent memory' });
    const playbooks = await within(panel).findByRole('region', { name: 'Playbooks' });
    expect(within(playbooks).getByText('Active procedure')).toBeTruthy();
    expect(within(playbooks).getByText('Draft procedure')).toBeTruthy();
    expect(within(playbooks).getByText('Not yet admitted — not available for retrieval.')).toBeTruthy();
    expect(within(playbooks).queryByText('Retired procedure')).toBeNull();
    expect(within(playbooks).queryByRole('button')).toBeNull();
    expect(api.getAgentMemory).toHaveBeenCalledWith('agent-1', 'root-1');
    expect(api.getAgentPlaybooks).toHaveBeenCalledWith('agent-1', 'root-1');

    await fireEvent.change(within(playbooks).getByLabelText('Show'), { target: { value: 'history' } });
    expect(await within(playbooks).findByText('Retired procedure')).toBeTruthy();
    expect(within(playbooks).queryByText('Active procedure')).toBeNull();
    expect(within(playbooks).queryByText('Draft procedure')).toBeNull();
  });
});
