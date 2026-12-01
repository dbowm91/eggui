import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen } from '@testing-library/svelte';
import type { AgentNoteRecord, AgentTreeNode } from '../../api';

vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return { ...actual, agentNotes: vi.fn(), createAgentNote: vi.fn() };
});
import { agentNotes, type AgentNoteRecord as Note } from '../../api';
import AgentNotes from './AgentNotes.svelte';

function node(id: string): AgentTreeNode {
  return { id, bot_id: null, kind: 'subagent', parent_agent_id: 'root', depth: 1, lifetime: 'persistent', state: 'active', name: 'Subject', instructions: null, conversation_id: null, folder_id: null, workspace_id: null, model_connection_id: null, model_id: null, slot_budget: 0, daily_token_budget: 0, budget_percent: null, workspace_mode: 'share', tools: [], tools_mode: 'restricted', created_at_ms: 1, updated_at_ms: 1, retired_at_ms: null, archived_at_ms: null, superseded_by: null, slots_used: 0, slots_available: 0, active_group: null, last_activity_at_ms: 0, children: [] };
}
const note: Note = { id: 'note-1', author_agent_id: 'lead', subject_agent_id: 'subject', body: 'Private calibration detail', tags: 'skills', created_at_ms: 1, updated_at_ms: 1 };

beforeEach(() => vi.mocked(agentNotes).mockReset().mockResolvedValue([note]));
afterEach(() => cleanup());

describe('AgentNotes', () => {
  it('shows an ancestor-visible note', async () => {
    render(AgentNotes, { props: { agent: node('subject'), viewerAgentId: 'root' } });
    expect(await screen.findByText('Private calibration detail')).toBeTruthy();
  });

  it('never requests or renders notes when the viewer is the subject', () => {
    render(AgentNotes, { props: { agent: node('subject'), viewerAgentId: 'subject' } });
    expect(screen.getByText('Notes are hidden from their subject.')).toBeTruthy();
    expect(screen.queryByText('Private calibration detail')).toBeNull();
    expect(agentNotes).not.toHaveBeenCalled();
  });
});
