import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';

vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return { ...actual, agentTree: vi.fn(), listAgentTeams: vi.fn(), getAgentActivity: vi.fn(), getAgent: vi.fn(), getAgentMemory: vi.fn(), getAgentPlaybooks: vi.fn(), getTaskGroup: vi.fn(), ownerQueue: vi.fn(), manageAgentLifecycle: vi.fn() };
});

import * as api from '../../api';
import { agentsState } from '../../agents-state.svelte';
import { app } from '../../app-state.svelte';
import AgentsPage from './AgentsPage.svelte';
import type { AgentTreeNode } from '../../api';

function node(id: string, name: string, depth: number, children: AgentTreeNode[] = []): AgentTreeNode {
  return {
    id, bot_id: depth === 0 ? 'bot-root' : null, kind: depth === 0 ? 'main' : 'lead',
    parent_agent_id: depth ? 'parent' : null, depth, lifetime: 'persistent', state: 'active',
    name, instructions: null, conversation_id: null, folder_id: null, workspace_id: null,
    model_connection_id: null, model_id: null, slot_budget: 3, daily_token_budget: 1200, budget_percent: null, workspace_mode: 'share', tools: [], tools_mode: 'restricted',
    created_at_ms: 1, updated_at_ms: 10, retired_at_ms: null, archived_at_ms: null,
    superseded_by: null, slots_used: depth ? 0 : 2, slots_available: depth ? 1 : 1,
    active_group: { id: 'g1', title: 'Prepare release', state: 'active' },
    last_activity_at_ms: 10, children
  };
}

beforeEach(() => {
  agentsState.reset();
  app.codingWorkspaceManagerOpen = false;
  app.codingWorkspaceFocusId = '';
  vi.mocked(api.agentTree).mockReset().mockResolvedValue([]);
  vi.mocked(api.listAgentTeams).mockReset().mockResolvedValue({ teams: [] });
  vi.mocked(api.getAgentActivity).mockReset().mockResolvedValue({ agent_id: '', entries: [] });
  vi.mocked(api.getAgent).mockReset();
  vi.mocked(api.getAgentPlaybooks).mockReset().mockResolvedValue([]);
  vi.mocked(api.getAgentMemory).mockReset().mockResolvedValue({
    agent_id: 'lead', folder_id: 'folder-1', lifetime: 'persistent', state: 'active', read_only: false,
    memories: [{ id: 'memory-1', scope: 'project', folder_id: 'folder-1', kind: 'fact', title: 'Build preference', content: 'Keep the change small.', retrieval_keys: '', confidence: 1, importance: 3, sensitivity: 'normal', pinned: false, origin: 'manual', status: 'active', cold: false, cold_at_ms: null, valid_from_ms: 1, valid_to_ms: null, superseded_by: null, source_conversation_id: null, source_message_id: null, source_run_id: null, source_label: null, source_excerpt: null, evidence_role: 'owner', entities: [], created_at_ms: 1, updated_at_ms: 2, last_used_at_ms: null, use_count: 0, user_edited: false }],
    episodes: [{ id: 'episode-1', agent_id: 'lead', scope: 'project', folder_id: 'folder-1', conversation_id: 'conversation-1', group_id: null, title: 'First task', summary: 'Completed the first task.', source: 'task', started_at_ms: 1, ended_at_ms: 2, through_message_id: null, created_at_ms: 2 }],
    nodes: [{ id: 'node-1', agent_id: 'lead', scope: 'project', folder_id: 'folder-1', parent_id: null, level: 1, title: 'Conversation summary', summary: 'A compact summary.', through_message_id: null, version: 1, updated_at_ms: 2 }]
  });
  vi.mocked(api.getTaskGroup).mockReset().mockImplementation(async id => ({
    group: { id, lead_agent_id: 'lead', parent_group_id: null, title: 'Group', goal: 'Goal', state: 'active', priority: 1, budget_tokens: 0, spent_tokens: 0, deadline_ms: null, repurposed_from_group_id: null, created_at_ms: 1, updated_at_ms: 2 },
    items: [], events: [], rollup: { total_items: 0, done_items: 0, blocked_items: 0, active_items: 0, spent_tokens: 0, budget_tokens: 0 }
  }));
  vi.mocked(api.ownerQueue).mockReset().mockResolvedValue([]);
  vi.mocked(api.manageAgentLifecycle).mockReset().mockResolvedValue({});
});
afterEach(() => { cleanup(); agentsState.reset(); app.codingWorkspaceManagerOpen = false; app.codingWorkspaceFocusId = ''; });

describe('AgentsPage', () => {
  it('renders a three-level tree, slot usage, token budget and active group', async () => {
    const subLead = node('sub-lead', 'Sub-lead', 2);
    const lead = node('lead', 'Lead', 1, [subLead]);
    vi.mocked(api.agentTree).mockResolvedValue([node('root', 'Root agent', 0, [lead])]);
    render(AgentsPage, { props: { agentId: null } });
    await screen.findByRole('tab', { name: 'Agents' });
    await fireEvent.click(screen.getByRole('tab', { name: 'Agents' }));
    expect(await screen.findByRole('link', { name: 'Sub-lead' })).toBeTruthy();
    expect(screen.getByText('2 used of 3 · 1 available')).toBeTruthy();
    expect(screen.getAllByText('1,200').length).toBeGreaterThan(0);
    expect(screen.getAllByText('Prepare release').length).toBeGreaterThan(0);
    expect(screen.getByRole('link', { name: 'Lead' }).getAttribute('href')).toBe('#/agents/lead');
  });

  it('defaults to Teams and keeps leads and groups nested under each main bot', async () => {
    const lead = node('lead', 'Release lead', 1);
    vi.mocked(api.agentTree).mockResolvedValue([node('root', 'Main root', 0, [lead])]);
    vi.mocked(api.listAgentTeams).mockResolvedValue({ teams: [{
      root_agent_id: 'root', root_name: 'Main root', bot_id: 'bot-root', bot_name: 'Mira', autonomous: true, state: 'active',
      slot_budget: 4, slots_used: 1, daily_token_budget: 1200, spent_tokens_today: 180,
      leads: [{ id: 'lead', name: 'Release lead', kind: 'lead', state: 'active', group_id: 'group-1', group_title: 'Release plan', members: 2, open_items: 1 }],
      agents: [
        { id: 'root', name: 'Main root', kind: 'main', state: 'active', parent_agent_id: null, slot_budget: 4, slots_used: 1 },
        { id: 'lead', name: 'Release lead', kind: 'lead', state: 'active', parent_agent_id: 'root', slot_budget: 2, slots_used: 1 }
      ],
      groups: [{ id: 'group-1', title: 'Release plan', state: 'active', goal: 'Prepare release', lead_agent_id: 'lead', item_count: 4, open_items: 1 }]
    }] });
    render(AgentsPage, { props: { agentId: null } });

    await screen.findByRole('tab', { name: 'Teams' });
    expect(screen.getByRole('tab', { name: 'Teams' }).getAttribute('aria-selected')).toBe('true');
    const team = (await screen.findByRole('heading', { name: 'Mira' })).closest('article');
    expect(team?.textContent).toContain('Autonomous');
    expect(team?.textContent).toContain('1 used of 4 · 3 available');
    expect(team?.textContent).toContain('180 spent of 1,200');
    expect(team?.textContent).toContain('Release plan');
    expect(team?.querySelectorAll('a[href="#/agents/lead"]').length).toBeGreaterThanOrEqual(2);
    expect(team?.closest('ul[aria-label="Main bot teams"]')).toBeTruthy();
  });

  it('lets the owner select an agent for memory and activity', async () => {
    const lead = node('lead', 'Lead', 1);
    vi.mocked(api.agentTree).mockResolvedValue([node('root', 'Root agent', 0, [lead])]);
    vi.mocked(api.getAgentActivity).mockResolvedValue({ agent_id: 'root', entries: [
      { id: 'old', at_ms: 100, kind: 'work', summary: 'Older event', detail: null },
      { id: 'new', at_ms: 200, kind: 'audit', summary: 'Newest event', detail: 'Action detail' }
    ] });
    render(AgentsPage, { props: { agentId: null } });

    await screen.findByRole('tab', { name: 'Memory' });
    await fireEvent.click(screen.getByRole('tab', { name: 'Memory' }));
    expect(await screen.findByText('Build preference')).toBeTruthy();
    expect(api.getAgentMemory).toHaveBeenCalledWith('root', 'root');
    await fireEvent.change(screen.getByRole('combobox', { name: 'Agent memory' }), { target: { value: 'lead' } });
    await waitFor(() => expect(api.getAgentMemory).toHaveBeenCalledWith('lead', 'root'));

    await screen.findByRole('tab', { name: 'Activity' });
    await fireEvent.click(screen.getByRole('tab', { name: 'Activity' }));
    expect(await screen.findByText('Newest event')).toBeTruthy();
    expect(api.getAgentActivity).toHaveBeenCalledWith('root');
    const list = screen.getByText('Newest event').closest('ol');
    expect(list?.querySelector('li')?.textContent).toContain('Newest event');
    expect(screen.getByText('audit')).toBeTruthy();
    await fireEvent.change(screen.getByLabelText('Agent activity'), { target: { value: 'lead' } });
    await waitFor(() => expect(api.getAgentActivity).toHaveBeenCalledWith('lead'));
  });

  it('shows one agent and its groups on a detail route', async () => {
    const agent = node('lead', 'Lead detail', 1);
    vi.mocked(api.getAgent).mockResolvedValue({
      agent,
      groups: [{ id: 'g1', lead_agent_id: 'lead', parent_group_id: null, title: 'Active group', goal: 'Ship it', state: 'active', priority: 2, budget_tokens: 0, spent_tokens: 0, deadline_ms: null, repurposed_from_group_id: null, created_at_ms: 1, updated_at_ms: 2 }],
      workspace: { mode: 'own', id: 'workspace-1', title: 'Release tree', state: 'stopped' },
      tool_policy: { tools: [], removed: [] }, delegation_refusals: [],
    });
    render(AgentsPage, { props: { agentId: 'lead' } });
    expect(await screen.findByRole('heading', { name: 'Lead detail' })).toBeTruthy();
    expect(screen.getAllByText('Active group').length).toBeGreaterThan(0);
    expect(screen.getByText('own')).toBeTruthy();
    expect(screen.getByText('Release tree')).toBeTruthy();
    expect(screen.getByText('stopped')).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: 'Manage workspace' }));
    expect(app.codingWorkspaceFocusId).toBe('workspace-1');
    expect(app.codingWorkspaceManagerOpen).toBe(true);
    expect(screen.getByRole('link', { name: 'All agents' })).toBeTruthy();
    expect(await screen.findByRole('heading', { name: 'Agent memory' })).toBeTruthy();
    expect(await screen.findByText('Build preference')).toBeTruthy();
    expect(screen.getByText('First task')).toBeTruthy();
    expect(screen.getByText('Conversation summary')).toBeTruthy();
    expect(api.getAgentMemory).toHaveBeenCalledWith('lead', 'lead');
  });

  it('shows recent delegation refusals with their reason code and shortfall', async () => {
    const agent = node('lead', 'Lead detail', 1);
    vi.mocked(api.getAgent).mockResolvedValue({
      agent,
      groups: [],
      workspace: { mode: 'own', id: 'workspace-1', title: 'Release tree', state: 'stopped' },
      tool_policy: { tools: [], removed: [] },
      delegation_refusals: [
        { requested_title: 'Migrate the schema', reason_code: 'budget_over_allowance', detail: 'The request needs 400000 tokens; the remaining allowance is 250000.', created_at_ms: 3 },
        { requested_title: 'Audit the tree', reason_code: 'budget_floor', detail: 'A child budget must clear the 250000 floor.', created_at_ms: 2 }
      ]
    });
    render(AgentsPage, { props: { agentId: 'lead' } });
    const heading = await screen.findByRole('heading', { name: 'Recent delegation refusals' });
    const items = heading.closest('section')?.querySelectorAll('li') ?? [];
    expect(items).toHaveLength(2);
    expect(items[0].textContent).toContain('Migrate the schema');
    expect(items[0].textContent).toContain('budget_over_allowance');
    expect(items[0].textContent).toContain('remaining allowance is 250000');
    expect(items[1].textContent).toContain('Audit the tree');
    expect(items[1].textContent).toContain('budget_floor');
  });

  it('lists a retired bot once and restores it from the agents tab', async () => {
    // The archived agent under the retired root is not listed on its own:
    // restoring the root brings it back with it.
    const archived = { ...node('archived', 'Archived lead', 1), state: 'archived' as const, parent_agent_id: 'retired-root' };
    const retired = { ...node('retired-root', 'Retired bot', 0), state: 'retired' as const, children: [archived] };
    vi.mocked(api.agentTree).mockResolvedValue([retired]);
    render(AgentsPage, { props: { agentId: null } });
    await screen.findByRole('tab', { name: 'Agents' });
    await fireEvent.click(screen.getByRole('tab', { name: 'Agents' }));
    expect(await screen.findByRole('heading', { name: 'Retired agents' })).toBeTruthy();
    expect(screen.getAllByRole('button', { name: /Restore/ })).toHaveLength(1);
    expect(screen.queryByRole('button', { name: 'Restore Archived lead' })).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: 'Restore Retired bot' }));
    expect(api.manageAgentLifecycle).toHaveBeenCalledWith('retired-root', expect.objectContaining({ action: 'restore' }));
  });

  it('links to all work items without changing the owner queue destination', async () => {
    vi.mocked(api.agentTree).mockResolvedValue([node('root', 'Root agent', 0)]);
    render(AgentsPage, { props: { agentId: null } });

    const heading = await screen.findByRole('heading', { name: 'Owner queue' });
    const section = heading.closest('section');
    expect(section?.querySelector('a[href="#/queue"]')?.textContent).toBe('Open owner queue');
    expect(section?.querySelector('a[href="#/tasks"]')?.textContent).toBe('View all work items');
  });

  it('shows explicit empty and retryable error states', async () => {
    vi.mocked(api.agentTree).mockResolvedValueOnce([]).mockRejectedValueOnce(new Error('Server offline'));
    const view = render(AgentsPage, { props: { agentId: null } });
    expect(await screen.findByRole('heading', { name: 'No agents yet' })).toBeTruthy();
    await agentsState.load();
    expect((await screen.findByRole('alert')).textContent).toContain('Server offline');
    expect(screen.getByRole('button', { name: 'Retry' })).toBeTruthy();
    view.unmount();
  });
});
