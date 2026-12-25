import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import type { AgentMessageRecord, AgentTreeNode, OwnerQueueItem } from '../../api';

vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return { ...actual, agentTree: vi.fn(), ownerQueue: vi.fn(), memoryQuarantine: vi.fn(), question: vi.fn(), answerAgentQuestion: vi.fn() };
});
import { agentTree, answerAgentQuestion, memoryQuarantine, ownerQueue, question } from '../../api';
import { ownerQueueState } from '../../owner-queue-state.svelte';
import OwnerQueue from './OwnerQueue.svelte';

const root: AgentTreeNode = {
  id: 'root', bot_id: 'bot', kind: 'main', parent_agent_id: null, depth: 0, lifetime: 'persistent', state: 'active',
  name: 'Root', instructions: null, conversation_id: 'conversation', folder_id: null, workspace_id: null,
  model_connection_id: null, model_id: null, slot_budget: 2, daily_token_budget: 1000, budget_percent: null, workspace_mode: 'share', tools: [], tools_mode: 'restricted', created_at_ms: 1, updated_at_ms: 1,
  retired_at_ms: null, archived_at_ms: null, superseded_by: null, slots_used: 0, slots_available: 2,
  active_group: null, last_activity_at_ms: 1, children: []
};
const rootQuestion: OwnerQueueItem = {
  id: 'root-message-1', kind: 'root_question', group_id: null, group_title: null, item_id: null,
  agent_id: 'root', reason: 'Choose the next step.', created_at_ms: 1
};
const answered: AgentMessageRecord = {
  id: 'answer-1', from_agent_id: 'root', to_agent_id: 'root', group_id: null, item_id: null,
  kind: 'answer', body: 'Ship it', status: 'closed', created_at_ms: 2, read_at_ms: null, answered_at_ms: 2
};

beforeEach(() => {
  ownerQueueState.reset();
  vi.mocked(agentTree).mockReset().mockResolvedValue([root]);
  vi.mocked(ownerQueue).mockReset().mockResolvedValue([rootQuestion]);
  vi.mocked(memoryQuarantine).mockReset().mockResolvedValue([]);
  vi.mocked(question).mockReset();
  vi.mocked(answerAgentQuestion).mockReset().mockResolvedValue(answered);
});
afterEach(() => { cleanup(); ownerQueueState.reset(); });

describe('OwnerQueue', () => {
  it('answers a root-message queue row through the agent question route', async () => {
    render(OwnerQueue);
    expect(await screen.findByText('Choose the next step.')).toBeTruthy();
    await fireEvent.input(screen.getByLabelText('Your answer'), { target: { value: 'Ship it' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Answer root question' }));
    expect(answerAgentQuestion).toHaveBeenCalledWith('root', 'root-message-1', 'Ship it');
    expect(question).not.toHaveBeenCalled();
  });

  it('has no agents link above the queue', async () => {
    // The queue is a tab of its own; a link back to the agents tab at the top
    // of it had no reason to be there.
    render(OwnerQueue);
    expect(await screen.findByRole('heading', { name: 'Owner queue' })).toBeTruthy();
    expect(screen.queryByRole('link', { name: 'Agents' })).toBeNull();
  });

  it('keeps the answer button disabled until the owner writes something', async () => {
    render(OwnerQueue);
    expect(await screen.findByText('Choose the next step.')).toBeTruthy();
    expect((screen.getByRole('button', { name: 'Answer root question' }) as HTMLButtonElement).disabled).toBe(true);
    expect(answerAgentQuestion).not.toHaveBeenCalled();
  });

  it('links a work review to its matching work item instead of repeating the waive action', async () => {
    vi.mocked(ownerQueue).mockResolvedValue([{
      id: 'review-row', kind: 'work_review', group_id: 'group-1', group_title: 'Release group',
      item_id: 'item-1', agent_id: 'producer', reason: 'Awaiting verification.', created_at_ms: 2
    }]);
    render(OwnerQueue);
    expect(await screen.findByText('Awaiting verification.')).toBeTruthy();
    const link = screen.getByRole('link', { name: 'Open in Work items' });
    expect(link.getAttribute('href')).toBe('#/tasks?group=group-1&state=review&item=item-1');
    expect(screen.queryByRole('button', { name: 'Waive review item' })).toBeNull();
  });
});
