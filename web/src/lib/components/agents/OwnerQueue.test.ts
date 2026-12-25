import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import type { AgentMessageRecord, AgentTreeNode, MemoryQuarantineItem, OwnerQueueItem } from '../../api';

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

describe('Owner queue fetch ownership', () => {
  function deferred<T>() {
    let resolve!: (value: T) => void;
    let reject!: (reason?: unknown) => void;
    const promise = new Promise<T>((res, rej) => { resolve = res; reject = rej; });
    return { promise, resolve, reject };
  }

  const quarantineItem = (id: string): MemoryQuarantineItem => ({
    id, title: 'Memory ' + id, content: 'Content', kind: 'episode', origin: 'agent',
    status: 'quarantined', confidence: 0.4, evidence_role: 'support', created_at_ms: 1, updated_at_ms: 1
  });

  it('does not let a pre-answer queue snapshot replace the forced refresh', async () => {
    const staleTree = deferred<AgentTreeNode[]>();
    vi.mocked(agentTree).mockReturnValueOnce(staleTree.promise).mockResolvedValue([root]);
    vi.mocked(ownerQueue).mockResolvedValue([{ ...rootQuestion, reason: 'Answered question.' }]);

    const stale = ownerQueueState.refresh();
    await vi.waitFor(() => expect(agentTree).toHaveBeenCalledTimes(1));
    await ownerQueueState.answerRootQuestion('root', 'root-message-1', 'Ship it');
    expect(ownerQueueState.rows.map(row => row.item.reason)).toEqual(['Answered question.']);

    staleTree.resolve([root]);
    await stale;

    expect(ownerQueueState.rows.map(row => row.item.reason)).toEqual(['Answered question.']);
    expect(ownerQueueState.loading).toBe(false);
  });

  it('keeps the newest quarantined memory response when an older one arrives later', async () => {
    const first = deferred<MemoryQuarantineItem[]>();
    const second = deferred<MemoryQuarantineItem[]>();
    vi.mocked(memoryQuarantine).mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);

    const older = ownerQueueState.loadQuarantine();
    const newer = ownerQueueState.loadQuarantine();
    second.resolve([quarantineItem('new')]);
    await newer;
    expect(ownerQueueState.quarantine.map(item => item.id)).toEqual(['new']);

    first.resolve([quarantineItem('old')]);
    await older;
    expect(ownerQueueState.quarantine.map(item => item.id)).toEqual(['new']);
    expect(ownerQueueState.quarantineLoading).toBe(false);
  });

  it('ignores an older quarantine failure after newer data landed', async () => {
    const first = deferred<MemoryQuarantineItem[]>();
    const second = deferred<MemoryQuarantineItem[]>();
    vi.mocked(memoryQuarantine).mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);

    const older = ownerQueueState.loadQuarantine();
    const newer = ownerQueueState.loadQuarantine();
    second.resolve([quarantineItem('new')]);
    await newer;
    first.reject(new Error('offline'));
    await older;

    expect(ownerQueueState.quarantine.map(item => item.id)).toEqual(['new']);
    expect(ownerQueueState.quarantineError).toBe('');
  });

  it('reset discards in-flight queue and quarantine responses', async () => {
    const queue = deferred<AgentTreeNode[]>();
    const quarantine = deferred<MemoryQuarantineItem[]>();
    vi.mocked(agentTree).mockReturnValueOnce(queue.promise);
    vi.mocked(memoryQuarantine).mockReturnValueOnce(quarantine.promise);

    const refreshing = ownerQueueState.refresh();
    const loading = ownerQueueState.loadQuarantine();
    expect(ownerQueueState.loading).toBe(true);
    expect(ownerQueueState.quarantineLoading).toBe(true);

    ownerQueueState.reset();
    expect(ownerQueueState.loading).toBe(false);
    expect(ownerQueueState.quarantineLoading).toBe(false);

    queue.resolve([root]);
    quarantine.resolve([quarantineItem('old')]);
    await Promise.all([refreshing, loading]);

    expect(ownerQueueState.roots).toEqual([]);
    expect(ownerQueueState.rows).toEqual([]);
    expect(ownerQueueState.quarantine).toEqual([]);
    expect(ownerQueueState.loading).toBe(false);
    expect(ownerQueueState.quarantineLoading).toBe(false);
  });
});

