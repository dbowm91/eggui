import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import type { AgentTreeNode, TaskGroupDetail } from '../../api';

vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return { ...actual, agentTree: vi.fn(), getTaskGroup: vi.fn(), blackboardEntries: vi.fn(), taskGroupArchive: vi.fn() };
});
import { agentTree, blackboardEntries, getTaskGroup, taskGroupArchive } from '../../api';
import GroupBoard from './GroupBoard.svelte';

const lead: AgentTreeNode = {
  id: 'lead', bot_id: null, kind: 'lead', parent_agent_id: 'root', depth: 1, lifetime: 'persistent', state: 'active',
  name: 'Lead', instructions: null, conversation_id: null, folder_id: null, workspace_id: null,
  model_connection_id: null, model_id: null, slot_budget: 2, daily_token_budget: 1000, budget_percent: null, workspace_mode: 'share', tools: [], tools_mode: 'restricted', created_at_ms: 1, updated_at_ms: 1,
  retired_at_ms: null, archived_at_ms: null, superseded_by: null, slots_used: 0, slots_available: 2,
  active_group: { id: 'group-1', title: 'Audit the tree', state: 'active' }, last_activity_at_ms: 1, children: []
};
const group = {
  group: { id: 'group-1', lead_agent_id: 'lead', title: 'Audit the tree', goal: 'Check every level', state: 'active', budget_tokens: 20000, created_at_ms: 1, updated_at_ms: 1 },
  rollup: { spent_tokens: 0, budget_tokens: 20000, done_items: 0, blocked_items: 0, active_items: 0 },
  items: [], events: [], messages: [], notes: [], blackboard: [], results: [], evidence: []
} as unknown as TaskGroupDetail;

beforeEach(() => {
  vi.mocked(agentTree).mockReset().mockResolvedValue([lead]);
  vi.mocked(getTaskGroup).mockReset().mockResolvedValue(group);
  vi.mocked(blackboardEntries).mockReset().mockResolvedValue([]);
  vi.mocked(taskGroupArchive).mockReset().mockResolvedValue('# Audit the tree');
});
afterEach(() => cleanup());

describe('GroupBoard', () => {
  it('offers a read-only archive of the group', async () => {
    render(GroupBoard, { props: { groupId: 'group-1' } });
    expect(await screen.findByText('Audit the tree')).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Download Markdown' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Download JSON' })).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: 'Download Markdown' }));
    expect(taskGroupArchive).toHaveBeenCalledWith('group-1', 'md');
  });

  it('reports an archive that the server cannot produce', async () => {
    vi.mocked(taskGroupArchive).mockReset().mockRejectedValue(new Error('The group archive is not available yet.'));
    render(GroupBoard, { props: { groupId: 'group-1' } });
    expect(await screen.findByText('Audit the tree')).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: 'Download JSON' }));
    expect(await screen.findByRole('alert')).toBeTruthy();
  });
});
