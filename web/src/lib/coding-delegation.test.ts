import { describe, expect, it } from 'vitest';
import {
  codingActivityLabel,
  codingActivityLabelLimit,
  codingActivityRowLimit,
  codingDelegationSettingsPatch,
  codingDelegationSettingsValues,
  codingModelGroups,
  codingModelValue,
  codingResultFromContent,
  isLoopbackHost,
  parseCodingModel,
  parseCodingResultPart,
  presentWorkEvents,
  validateCodingDelegationSettings,
  validateCodingProxyUrl
} from './coding-delegation';
import type { WorkEvent } from './api';

const validDraft = {
  model: '',
  agent: 'build',
  networkMode: 'allow',
  proxyUrl: '',
  turnTimeoutSeconds: 1_800 as number | string | undefined,
  maxCallsPerRun: 3 as number | string | undefined
};

const current = {
  model: '',
  agent: 'build',
  networkMode: 'allow' as const,
  proxyUrl: '',
  turnTimeoutSeconds: 1_800,
  maxCallsPerRun: 3
};

function codingEvent(label: string, index = 0): WorkEvent {
  return { phase: 'coding', label, at_ms: index };
}

describe('coding model IDs', () => {
  it('keeps a model ID containing / after the double-colon separator', () => {
    expect(parseCodingModel('conn_1::anthropic/claude-sonnet-4')).toEqual({
      connectionId: 'conn_1',
      modelId: 'anthropic/claude-sonnet-4'
    });
    expect(codingModelValue('conn_1', 'anthropic/claude-sonnet-4')).toBe('conn_1::anthropic/claude-sonnet-4');
  });

  it('splits at the first separator so the model part can contain :: as text', () => {
    expect(parseCodingModel('conn::model::variant')).toEqual({
      connectionId: 'conn',
      modelId: 'model::variant'
    });
  });

  it('rejects empty, separator-only and control-character values', () => {
    expect(parseCodingModel('')).toBeNull();
    expect(parseCodingModel('conn')).toBeNull();
    expect(parseCodingModel('::model')).toBeNull();
    expect(parseCodingModel('conn::')).toBeNull();
    expect(parseCodingModel('conn::bad\nmodel')).toBeNull();
    expect(parseCodingModel(`conn::${'m'.repeat(401)}`)).toBeNull();
  });

  it('builds connection-scoped picker groups and keeps a saved undiscovered value', () => {
    const groups = codingModelGroups(
      [{ id: 'c1', name: 'Local' }, { id: 'c2', name: 'Remote' }],
      {
        c1: [{ id: 'llama3:8b' }, { id: 'qwen' }],
        c2: [{ id: 'anthropic/claude-sonnet-4' }]
      },
      'c1::removed-model'
    );
    expect(groups.map(group => group.connectionName)).toEqual(['Local', 'Remote', 'Local (saved)']);
    expect(groups[0].options.map(option => option.value)).toEqual(['c1::llama3:8b', 'c1::qwen']);
    expect(groups[1].options[0].value).toBe('c2::anthropic/claude-sonnet-4');
    expect(groups[2].options[0].value).toBe('c1::removed-model');
  });

  it('deduplicates a saved value that discovery still lists', () => {
    const groups = codingModelGroups(
      [{ id: 'c1', name: 'Local' }],
      { c1: [{ id: 'qwen' }] },
      'c1::qwen'
    );
    expect(groups).toHaveLength(1);
    expect(groups[0].options).toHaveLength(1);
  });

  it('does not add a group for an invalid saved value', () => {
    const groups = codingModelGroups([{ id: 'c1', name: 'Local' }], {}, 'not-a-selection');
    expect(groups).toEqual([]);
  });
});

describe('coding proxy URL validation', () => {
  it('accepts https for a remote host and http for loopback', () => {
    expect(validateCodingProxyUrl('https://proxy.example:8443')).toBeNull();
    expect(validateCodingProxyUrl('http://127.0.0.1:3128')).toBeNull();
    expect(validateCodingProxyUrl('http://localhost:3128')).toBeNull();
    expect(validateCodingProxyUrl('http://[::1]:3128')).toBeNull();
  });

  it('rejects plain http for a non-loopback host', () => {
    expect(validateCodingProxyUrl('http://proxy.example:3128')).toMatch(/https/i);
    expect(validateCodingProxyUrl('http://10.0.0.2:3128')).toMatch(/loopback/i);
    expect(validateCodingProxyUrl('http://proxy.localhost:3128')).toMatch(/loopback/i);
  });

  it('rejects other schemes, malformed values and embedded credentials', () => {
    expect(validateCodingProxyUrl('socks5://127.0.0.1:1080')).toMatch(/http/i);
    expect(validateCodingProxyUrl('not a url')).toMatch(/full proxy URL/i);
    expect(validateCodingProxyUrl('')).toMatch(/enter/i);
    expect(validateCodingProxyUrl('https://user:secret@proxy.example:8443')).toMatch(/credentials/i);
  });

  it('recognises loopback hosts directly', () => {
    expect(isLoopbackHost('127.0.0.1')).toBe(true);
    expect(isLoopbackHost('127.12.0.9')).toBe(true);
    expect(isLoopbackHost('[::1]')).toBe(true);
    expect(isLoopbackHost('example.com')).toBe(false);
    expect(isLoopbackHost('127.evil.example')).toBe(false);
  });
});

describe('coding delegation settings validation', () => {
  it('accepts the defaults', () => {
    expect(validateCodingDelegationSettings(validDraft)).toEqual({});
  });

  it('enforces the turn timeout range and whole seconds', () => {
    expect(validateCodingDelegationSettings({ ...validDraft, turnTimeoutSeconds: 59 }).turnTimeoutSeconds).toBeDefined();
    expect(validateCodingDelegationSettings({ ...validDraft, turnTimeoutSeconds: 3_601 }).turnTimeoutSeconds).toBeDefined();
    expect(validateCodingDelegationSettings({ ...validDraft, turnTimeoutSeconds: 60 }).turnTimeoutSeconds).toBeUndefined();
    expect(validateCodingDelegationSettings({ ...validDraft, turnTimeoutSeconds: 3_600 }).turnTimeoutSeconds).toBeUndefined();
    expect(validateCodingDelegationSettings({ ...validDraft, turnTimeoutSeconds: '90.5' }).turnTimeoutSeconds).toBeDefined();
  });

  it('enforces the per-run call limit', () => {
    expect(validateCodingDelegationSettings({ ...validDraft, maxCallsPerRun: 0 }).maxCallsPerRun).toBeDefined();
    expect(validateCodingDelegationSettings({ ...validDraft, maxCallsPerRun: 6 }).maxCallsPerRun).toBeDefined();
    expect(validateCodingDelegationSettings({ ...validDraft, maxCallsPerRun: 1 }).maxCallsPerRun).toBeUndefined();
    expect(validateCodingDelegationSettings({ ...validDraft, maxCallsPerRun: 5 }).maxCallsPerRun).toBeUndefined();
  });

  it('requires an agent and rejects unsafe names', () => {
    expect(validateCodingDelegationSettings({ ...validDraft, agent: '  ' }).agent).toBeDefined();
    expect(validateCodingDelegationSettings({ ...validDraft, agent: 'build agent' }).agent).toBeDefined();
    expect(validateCodingDelegationSettings({ ...validDraft, agent: 'review.2' }).agent).toBeDefined();
    expect(validateCodingDelegationSettings({ ...validDraft, agent: 'build' }).agent).toBeUndefined();
    expect(validateCodingDelegationSettings({ ...validDraft, agent: 'review-2' }).agent).toBeUndefined();
  });

  it('requires a valid proxy URL only when the mode is proxy', () => {
    expect(validateCodingDelegationSettings({ ...validDraft, networkMode: 'proxy' }).proxyUrl).toBeDefined();
    expect(validateCodingDelegationSettings({
      ...validDraft,
      networkMode: 'proxy',
      proxyUrl: 'http://proxy.example'
    }).proxyUrl).toBeDefined();
    expect(validateCodingDelegationSettings({
      ...validDraft,
      networkMode: 'proxy',
      proxyUrl: 'https://proxy.example'
    }).proxyUrl).toBeUndefined();
    expect(validateCodingDelegationSettings({
      ...validDraft,
      networkMode: 'allow',
      proxyUrl: ''
    }).proxyUrl).toBeUndefined();
  });

  it('still rejects a non-empty invalid saved proxy URL when the mode is not proxy', () => {
    expect(validateCodingDelegationSettings({
      ...validDraft,
      networkMode: 'offline',
      proxyUrl: 'http://proxy.example'
    }).proxyUrl).toBeDefined();
  });

  it('rejects a model without the double-colon separator', () => {
    expect(validateCodingDelegationSettings({ ...validDraft, model: 'connection:model' }).model).toBeDefined();
    expect(validateCodingDelegationSettings({ ...validDraft, model: 'c1::model/with/slash' }).model).toBeUndefined();
  });

  it('patches only the changed fields and normalises trimmed values', () => {
    expect(codingDelegationSettingsPatch(validDraft, current)).toEqual({});
    expect(codingDelegationSettingsPatch({
      model: ' c1::model ',
      agent: ' review ',
      networkMode: 'proxy',
      proxyUrl: ' https://proxy.example ',
      turnTimeoutSeconds: '900',
      maxCallsPerRun: '2'
    }, current)).toEqual({
      coding_model: 'c1::model',
      coding_agent: 'review',
      coding_network_mode: 'proxy',
      coding_proxy_url: 'https://proxy.example',
      coding_turn_timeout_seconds: 900,
      coding_max_calls_per_run: 2
    });
  });

  it('normalises an unknown mode to allow for a patch', () => {
    expect(codingDelegationSettingsValues({ ...validDraft, networkMode: 'bogus' }).networkMode).toBe('allow');
  });
});

describe('coding activity presentation', () => {
  it('trims a label to 240 characters and collapses raw output whitespace', () => {
    const long = `Running ${'x'.repeat(400)}\nsecond line\tthird`;
    const label = codingActivityLabel(long);
    expect(Array.from(label)).toHaveLength(codingActivityLabelLimit);
    expect(label.endsWith('…')).toBe(true);
    expect(label).not.toContain('\n');
    expect(label).not.toContain('\t');
  });

  it('keeps a short label intact and replaces an empty one', () => {
    expect(codingActivityLabel('  Reading src/main.ts  ')).toBe('Reading src/main.ts');
    expect(codingActivityLabel('   ')).toBe('Working');
  });

  it('redacts credential-shaped text as a second line of defence', () => {
    expect(codingActivityLabel('Running with api_key=sk-secret-value')).toContain('[redacted]');
    expect(codingActivityLabel('Authorization: Bearer abcdefghijklmnop')).toContain('[redacted]');
    expect(codingActivityLabel('api_key=sk-secret-value')).not.toContain('sk-secret-value');
  });

  it('caps one coding call at 120 rows and keeps the omitted count', () => {
    const events = Array.from({ length: 130 }, (_, index) => codingEvent(`step ${index}`, index));
    const presentation = presentWorkEvents(events);
    expect(presentation.events).toHaveLength(codingActivityRowLimit);
    expect(presentation.omitted).toBe(10);
    expect(presentation.hasCoding).toBe(true);
  });

  it('applies the cap per call and never drops non-coding phases', () => {
    const events: WorkEvent[] = [
      { phase: 'search', label: 'Searching', at_ms: 0 },
      ...Array.from({ length: 125 }, (_, index) => codingEvent(`first call ${index}`, index + 1)),
      { phase: 'search', label: 'Searching again', at_ms: 200 },
      ...Array.from({ length: 5 }, (_, index) => codingEvent(`second call ${index}`, index + 201))
    ];
    const presentation = presentWorkEvents(events);
    expect(presentation.events.filter(event => event.phase === 'coding')).toHaveLength(125);
    expect(presentation.omitted).toBe(5);
    expect(presentation.events[0].label).toBe('Searching');
    expect(presentation.events.filter(event => event.phase === 'search')).toHaveLength(2);
  });

  it('does not mutate the source events', () => {
    const source = [codingEvent(` ${'y'.repeat(300)} `)];
    presentWorkEvents(source);
    expect(source[0].label.startsWith(' ')).toBe(true);
  });

  it('passes an empty trace through', () => {
    expect(presentWorkEvents([])).toEqual({ events: [], omitted: 0, hasCoding: false });
  });
});

describe('coding result parsing', () => {
  it('parses a bounded result with files, artifacts, elapsed time and warnings', () => {
    const parsed = parseCodingResultPart({
      type: 'coding_result',
      workspace_id: 'ws_1',
      workspace_title: 'Pizza game',
      summary: 'Built the game.',
      changed_files: ['index.html', 'game.js'],
      changed_files_total: 2,
      artifacts: ['pizza-game.zip'],
      elapsed_seconds: 42.9,
      warnings: ['The event stream had a gap.']
    });
    expect(parsed).toEqual({
      type: 'coding_result',
      workspace_id: 'ws_1',
      workspace_title: 'Pizza game',
      summary: 'Built the game.',
      summary_truncated: false,
      changed_files: ['index.html', 'game.js'],
      changed_files_total: 2,
      changed_files_truncated: false,
      artifacts: ['pizza-game.zip'],
      artifacts_truncated: false,
      elapsed_seconds: 42,
      warnings: ['The event stream had a gap.'],
      warnings_truncated: false
    });
  });

  it('caps changed files at 50 and reports the total', () => {
    const files = Array.from({ length: 73 }, (_, index) => `src/file-${index}.ts`);
    const parsed = parseCodingResultPart({
      type: 'coding_result',
      workspace_id: 'ws_1',
      summary: '',
      changed_files: files
    });
    expect(parsed?.changed_files).toHaveLength(50);
    expect(parsed?.changed_files_total).toBe(73);
    expect(parsed?.changed_files_truncated).toBe(true);
  });

  it('treats a declared total above a pre-capped list as truncation', () => {
    const files = Array.from({ length: 50 }, (_, index) => `src/file-${index}.ts`);
    const parsed = parseCodingResultPart({
      type: 'coding_result',
      workspace_id: 'ws_1',
      changed_files: files,
      changed_files_total: 73
    });
    expect(parsed?.changed_files).toHaveLength(50);
    expect(parsed?.changed_files_total).toBe(73);
    expect(parsed?.changed_files_truncated).toBe(true);
  });

  it('keeps an empty result empty rather than inventing elapsed time or files', () => {
    const parsed = parseCodingResultPart({ type: 'coding_result', workspace_id: 'ws_1' });
    expect(parsed?.summary).toBe('');
    expect(parsed?.changed_files).toEqual([]);
    expect(parsed?.changed_files_total).toBeNull();
    expect(parsed?.elapsed_seconds).toBeNull();
    expect(parsed?.warnings).toEqual([]);
  });

  it('accepts the coding outcome elapsed_ms and changed_truncated aliases', () => {
    const files = Array.from({ length: 50 }, (_, index) => `src/file-${index}.ts`);
    const parsed = parseCodingResultPart({
      type: 'coding_result',
      workspace_id: 'ws_1',
      summary: 'Done.',
      changed_files: files,
      changed_truncated: true,
      elapsed_ms: 84_900
    });
    expect(parsed?.elapsed_seconds).toBe(84);
    expect(parsed?.changed_files_truncated).toBe(true);
    expect(parsed?.changed_files_total).toBeNull();
  });

  it('bounds the summary, artifact names and warnings', () => {
    const parsed = parseCodingResultPart({
      type: 'coding_result',
      workspace_id: 'ws_1',
      summary: 's'.repeat(4_100),
      artifacts: Array.from({ length: 25 }, (_, index) => `artifact-${index}`),
      warnings: Array.from({ length: 10 }, (_, index) => `warning ${index}`)
    });
    expect(parsed?.summary).toHaveLength(4_000);
    expect(parsed?.summary_truncated).toBe(true);
    expect(parsed?.artifacts).toHaveLength(20);
    expect(parsed?.artifacts_truncated).toBe(true);
    expect(parsed?.warnings).toHaveLength(8);
    expect(parsed?.warnings_truncated).toBe(true);
  });

  it('rejects non-coding parts and results without a workspace id', () => {
    expect(parseCodingResultPart({ type: 'work', workspace_id: 'ws_1' })).toBeNull();
    expect(parseCodingResultPart({ type: 'coding_result', workspace_id: '  ' })).toBeNull();
    expect(parseCodingResultPart(null)).toBeNull();
  });

  it('finds the part in a persisted message and survives malformed content', () => {
    const content = JSON.stringify([
      { type: 'text', text: 'Built it.' },
      { type: 'coding_result', workspace_id: 'ws_9', summary: 'Done.' }
    ]);
    expect(codingResultFromContent(content)?.workspace_id).toBe('ws_9');
    expect(codingResultFromContent('not json')).toBeNull();
    expect(codingResultFromContent('{}')).toBeNull();
    expect(codingResultFromContent('[{"type":"text","text":"x"}]')).toBeNull();
  });
});
