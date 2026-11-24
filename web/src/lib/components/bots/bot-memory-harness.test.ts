import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { readFileSync } from 'node:fs';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';

vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return {
    ...actual,
    assignBotMemoryProfile: vi.fn(),
    botMemoryHarness: vi.fn(),
    botMemoryHarnessLog: vi.fn(),
    createMemoryHarnessProfile: vi.fn(),
    createMemoryHarnessRun: vi.fn(),
    memoryHarnessProfiles: vi.fn(),
    patchBotMemoryHarness: vi.fn(),
    retireMemoryHarnessProfile: vi.fn(),
    rollbackBotMemoryProfile: vi.fn()
  };
});

import BotMemoryHarness from './BotMemoryHarness.svelte';
import * as api from '../../api';
import type { BotMemoryHarnessState, BotRecord, MemoryHarnessEdit, MemoryHarnessProfile, MemoryHarnessRun } from '../../api';

const bot = {
  id: 'b1', name: 'Ada', model_connection_id: 'connection-a', model_id: 'model-a'
} as unknown as BotRecord;
const profile: MemoryHarnessProfile = {
  id: 'default', name: 'default', version: 1, status: 'default', model_key: '*', parent_profile_id: null,
  config_json: JSON.stringify({ relevance_weight: 3 }), created_by: 'system', created_at_ms: 0,
  applied_at_ms: null, canary_until_ms: null, retired_at_ms: null
};
const state: BotMemoryHarnessState = {
  bot_id: 'b1', enabled: true, paused: false, active_profile_id: 'default', previous_profile_id: null,
  model_key: 'connection-a:model-a', profile_id: 'default', profile_version: 1, config_hash: 'hash',
  source: 'default', fallback_reason: null, last_evaluation: null
};
const run: MemoryHarnessRun = {
  id: 'run-1', profile_id: 'default', bot_id: 'b1', model_key: 'connection-a:model-a', kind: 'shadow',
  window_start_ms: 10, window_end_ms: 10, metrics_json: '{"evaluation_set":"m018-heldout-ranking-v1"}',
  cost_tokens: 0, status: 'completed', created_at_ms: 10
};

beforeEach(() => {
  vi.mocked(api.memoryHarnessProfiles).mockResolvedValue([profile]);
  vi.mocked(api.botMemoryHarness).mockResolvedValue(state);
  vi.mocked(api.botMemoryHarnessLog).mockResolvedValue({ decisions: [], limit: 20, max_bytes: 8192 });
  vi.mocked(api.createMemoryHarnessRun).mockResolvedValue(run);
  vi.mocked(api.patchBotMemoryHarness).mockResolvedValue(state);
  vi.mocked(api.assignBotMemoryProfile).mockResolvedValue(state);
  vi.mocked(api.rollbackBotMemoryProfile).mockResolvedValue(state);
  vi.mocked(api.createMemoryHarnessProfile).mockResolvedValue({ ...profile, id: 'draft-1', name: 'Draft', status: 'draft' });
  vi.mocked(api.retireMemoryHarnessProfile).mockResolvedValue({ retired: true });
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe('bot Memory Harness controls', () => {
  it('uses generated client contract types for bot-memory wire shapes', () => {
    const apiSource = readFileSync(`${process.cwd()}/src/lib/api.ts`, 'utf8');
    const generatedSource = readFileSync(`${process.cwd()}/src/lib/client-api.generated.ts`, 'utf8');
    const generatedImports = apiSource.match(/import type \{([\s\S]*?)\} from '\.\/client-api\.generated';/)?.[1] ?? '';
    const wireTypes = [
      'BotMemoryPolicy', 'BotMemoryEpisode', 'BotMemoryEpisodesResponse',
      'MemoryHarnessConfig', 'MemoryHarnessProfile', 'MemoryHarnessRun', 'MemoryHarnessEdit',
      'BotMemoryHarnessState', 'MemoryHarnessLog', 'ResolvedBotMemoryProfile',
      'NewMemoryHarnessProfile', 'NewMemoryHarnessRun', 'PatchBotMemoryHarness',
      'AssignBotMemoryProfile', 'RetireMemoryHarnessProfileResult'
    ];
    const importedTypes = [
      'BotMemoryPolicy', 'BotMemoryEpisodesResponse', 'BotMemoryHarnessState', 'MemoryHarnessConfig',
      'MemoryHarnessProfile', 'MemoryHarnessRun', 'MemoryHarnessLog', 'ResolvedBotMemoryProfile',
      'NewMemoryHarnessProfile', 'NewMemoryHarnessRun', 'PatchBotMemoryHarness',
      'AssignBotMemoryProfile', 'RetireMemoryHarnessProfileResult'
    ];
    for (const name of wireTypes) {
      expect(generatedSource).toMatch(new RegExp('export\\s+(?:interface|type)\\s+' + name + '\\b'));
    }
    for (const name of importedTypes) expect(generatedImports).toContain(name);
    expect(apiSource).not.toMatch(/^export\s+(?:interface|type)\s+(?:BotMemory[A-Z]\w*|MemoryHarness[A-Z]\w*|ResolvedBotMemoryProfile|NewMemoryHarness[A-Z]\w*)\b/m);
    expect(apiSource).not.toMatch(/patch:\s*\{\s*enabled\?: boolean;\s*paused\?: boolean\s*\}/);
    expect(apiSource).not.toMatch(/Promise<\{\s*retired:\s*boolean\s*\}>/);
  });

  it('loads profile state and evaluates the selected profile without provider usage', async () => {
    render(BotMemoryHarness, { props: { bot } });
    expect(await screen.findByText('Default profile in use.')).toBeTruthy();
    expect(screen.getByText('connection-a:model-a')).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: 'Evaluate' }));
    await waitFor(() => expect(api.createMemoryHarnessRun).toHaveBeenCalledWith({
      profile_id: 'default', bot_id: 'b1', kind: 'shadow'
    }));
    expect(await screen.findByRole('status')).toBeTruthy();
  });

  it('shows automatic decisions with predicted and observed outcomes and no approval action', async () => {
    const decision: MemoryHarnessEdit = {
      id: 'edit-1', candidate_id: 'candidate-1', bot_id: 'b1', profile_id: 'profile-1',
      previous_profile_id: null, model_key: 'connection-a:model-a', group_id: null, item_id: null,
      problem_key: 'paraphrase_miss', rationale: 'Raised relevance weight.',
      predicted_outcome: 'MRR improves.', observed_outcome: 'Held-out metrics passed.',
      evaluation_context_json: '{}', evidence_json: '{}', decision: 'kept', canary_result: 'passed',
      created_at_ms: 1700000000000, applied_at_ms: 1700000000000, settled_at_ms: 1700000000000
    };
    vi.mocked(api.botMemoryHarnessLog).mockResolvedValue({ decisions: [decision], limit: 20, max_bytes: 8192 });
    render(BotMemoryHarness, { props: { bot } });
    expect(await screen.findByText('Recent decisions')).toBeTruthy();
    expect(screen.getByText(/Validated candidates apply automatically/)).toBeTruthy();
    expect(screen.getByText(/predicted MRR improves/)).toBeTruthy();
    expect(screen.queryByRole('button', { name: /approve/i })).toBeNull();
  });

  it('shows the safe-default reason and submits the pause control', async () => {
    vi.mocked(api.botMemoryHarness).mockResolvedValue({ ...state, fallback_reason: 'model_mismatch' });
    render(BotMemoryHarness, { props: { bot } });
    expect(await screen.findByText(/Default in use — model mismatch/)).toBeTruthy();
    await fireEvent.click(screen.getByLabelText('Paused'));
    await waitFor(() => expect(api.patchBotMemoryHarness).toHaveBeenCalledWith('b1', { paused: true }));
  });

  it('shows canary sample size, observed and baseline rates, and the unmeasured reason', async () => {
    const decision: MemoryHarnessEdit = {
      id: 'edit-canary', candidate_id: 'candidate-canary', bot_id: 'b1', profile_id: 'profile-1',
      previous_profile_id: null, model_key: 'connection-a:model-a', group_id: null, item_id: null,
      problem_key: 'canary_health', rationale: 'Observed a bounded health window.',
      predicted_outcome: 'No regression.', observed_outcome: 'Canary sample was unmeasured.',
      evaluation_context_json: '{}',
      evidence_json: JSON.stringify({
        canary: true, decision: 'unmeasured', decision_reason: 'fewer_than_20_snapshots',
        unmeasured_reason: 'fewer_than_20_snapshots', sample_size: 12,
        observed_window: { snapshot_count: 12, snapshot_present_rate: 1, memory_omitted_rate: 0.25, zero_item_rate: 0, owner_context_failure_rate: 0, truncated_rate: null, mean_rendered_bytes: 90 },
        baseline_window: { snapshot_count: 23, snapshot_present_rate: 1, memory_omitted_rate: 0, zero_item_rate: 0, owner_context_failure_rate: 0, truncated_rate: null, mean_rendered_bytes: 100 }
      }),
      decision: 'kept', canary_result: 'unmeasured', created_at_ms: 1700000000000,
      applied_at_ms: 1700000000000, settled_at_ms: 1700000001000
    };
    vi.mocked(api.botMemoryHarnessLog).mockResolvedValue({ decisions: [decision], limit: 20, max_bytes: 8192 });
    render(BotMemoryHarness, { props: { bot } });
    expect(await screen.findByText(/Canary unmeasured · sample 12 snapshots/)).toBeTruthy();
    expect(screen.getByText(/omitted 25% vs baseline 0%/)).toBeTruthy();
    expect(screen.getByText(/Unmeasured: fewer_than_20_snapshots/)).toBeTruthy();
  });

  it('requires a completed same-model evaluation before assigning a profile', async () => {
    const draft: MemoryHarnessProfile = {
      ...profile, id: 'draft-1', name: 'Draft', status: 'draft', model_key: 'connection-a:model-a'
    };
    vi.mocked(api.memoryHarnessProfiles).mockResolvedValue([profile, draft]);
    vi.mocked(api.botMemoryHarness).mockResolvedValue({ ...state, last_evaluation: null });
    render(BotMemoryHarness, { props: { bot } });
    expect(await screen.findByText('Default profile in use.')).toBeTruthy();
    await fireEvent.change(screen.getByLabelText('Profile'), { target: { value: 'draft-1' } });
    expect(screen.getByRole('button', { name: 'Assign' })).toHaveProperty('disabled', true);
  });

  it('assigns, rolls back, and retires an evaluated profile', async () => {
    const draft: MemoryHarnessProfile = {
      ...profile, id: 'draft-1', name: 'Draft', status: 'draft', model_key: 'connection-a:model-a'
    };
    const evaluated: MemoryHarnessRun = {
      ...run, profile_id: draft.id, bot_id: 'b1', model_key: draft.model_key, status: 'completed'
    };
    vi.mocked(api.memoryHarnessProfiles).mockResolvedValue([profile, draft]);
    vi.mocked(api.botMemoryHarness).mockResolvedValue({ ...state, previous_profile_id: 'previous-1', last_evaluation: evaluated });
    render(BotMemoryHarness, { props: { bot } });
    expect(await screen.findByText('Default profile in use.')).toBeTruthy();
    await fireEvent.change(screen.getByLabelText('Profile'), { target: { value: 'draft-1' } });
    expect(screen.getByRole('button', { name: 'Assign' })).toHaveProperty('disabled', false);
    await fireEvent.click(screen.getByRole('button', { name: 'Assign' }));
    await waitFor(() => expect(api.assignBotMemoryProfile).toHaveBeenCalledWith('b1', 'draft-1'));
    await waitFor(() => expect(screen.queryByText('Loading harness…')).toBeNull());
    await fireEvent.click(screen.getByRole('button', { name: 'Rollback' }));
    await waitFor(() => expect(api.rollbackBotMemoryProfile).toHaveBeenCalledWith('b1'));
    await waitFor(() => expect(screen.queryByText('Loading harness…')).toBeNull());
    await fireEvent.change(screen.getByLabelText('Profile'), { target: { value: 'draft-1' } });
    await waitFor(() => expect(screen.queryByText('Loading harness…')).toBeNull());
    await fireEvent.click(screen.getByRole('button', { name: 'Retire' }));
    await waitFor(() => expect(api.retireMemoryHarnessProfile).toHaveBeenCalledWith('draft-1'));
  });

  it('creates a profile through bounded controls rather than free-form JSON', async () => {
    render(BotMemoryHarness, { props: { bot } });
    expect(await screen.findByText('Default profile in use.')).toBeTruthy();
    await fireEvent.click(screen.getByText('Create a bounded profile'));
    await fireEvent.input(screen.getByLabelText('Profile name'), { target: { value: 'Release profile' } });
    expect(screen.queryByLabelText(/JSON/i)).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: 'Create draft' }));
    await waitFor(() => expect(api.createMemoryHarnessProfile).toHaveBeenCalledWith(expect.objectContaining({
      name: 'Release profile', model_key: 'connection-a:model-a', parent_profile_id: 'default',
      config: expect.objectContaining({ relevance_weight: 3, candidate_limit: 32, second_pass_enabled: false })
    })));
    expect(await screen.findByText('Draft profile created. Evaluate it before assigning it.')).toBeTruthy();
  });
});
