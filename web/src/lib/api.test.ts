import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  ApiRequestError,
  addPlugin,
  answerQuestion,
  botMemoryProposals,
  bulkApplyMemoryProposals,
  bulkRejectMemoryProposals,
  allowBotCapability,
  denyBotCapability,
  getAgentActivity,
  getBotCapabilities,
  listAgentTeams,
  setBotAutonomy,
  botContextPreview,
  conversationContext,
  conversationArchived,
  callPluginTool,
  clearMemories,
  codingRuntime,
  codingRuntimeRollback,
  codingRuntimeSetup,
  codingArtifactPreview,
  removeCodingArtifact,
  libraryAsset,
  codingWorkspace,
  codingWorkspaceFiles,
  codingWorkspaces,
  codingWorkspaceStorage,
  conversations,
  createMemory,
  createPluginUiSession,
  createCodingWorkspace,
  deleteConversation,
  deleteCodingWorkspace,
  deleteCodingWorkspaceFiles,
  deletePlugin,
  health,
  measureCodingWorkspace,
  memories,
  memoryStatus,
  patchConversation,
  patchPlugin,
  pluginTools,
  pluginUiResource,
  plugins,
  probeCodingWorkspace,
  releasePluginUiSession,
  saveConnection,
  startCodingWorkspace,
  streamRunEvents,
  stopCodingWorkspace,
  subscribeToWorkspaceEvents,
  testPlugin,
  updateAppSettings,
  updateFolder,
  updateMemory,
  type AppSettings
} from './api';

afterEach(() => vi.unstubAllGlobals());

describe('agent teams and activity API', () => {
  it('loads team summaries and encodes the activity agent and limit', async () => {
    const fetchMock = vi.fn()
      .mockResolvedValueOnce(new Response(JSON.stringify({ teams: [] })))
      .mockResolvedValueOnce(new Response(JSON.stringify({ agent_id: 'agent/1', entries: [] })));
    vi.stubGlobal('fetch', fetchMock);

    await expect(listAgentTeams()).resolves.toEqual({ teams: [] });
    await expect(getAgentActivity('agent/1', 25)).resolves.toEqual({ agent_id: 'agent/1', entries: [] });

    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/agents/teams');
    expect(fetchMock.mock.calls[1][0]).toBe('/api/v1/agents/agent%2F1/activity?limit=25');
  });
});

describe('bot capability policy API', () => {
  it('uses the per-bot capability and autonomy routes with typed payloads', async () => {
    const summary = { bot_id: 'bot/1', autonomous: false, servers: [], denied: [], granted: [] };
    const fetchMock = vi.fn()
      .mockResolvedValueOnce(new Response(JSON.stringify(summary)))
      .mockResolvedValueOnce(new Response(JSON.stringify({ denied: [{ capability: 'server.tool', created_at_ms: 1 }] })))
      .mockResolvedValueOnce(new Response(JSON.stringify({ denied: [] })))
      .mockResolvedValueOnce(new Response(JSON.stringify({ autonomous: true })));
    vi.stubGlobal('fetch', fetchMock);

    await expect(getBotCapabilities('bot/1')).resolves.toEqual(summary);
    await denyBotCapability('bot/1', 'server.tool');
    await allowBotCapability('bot/1', 'server.tool');
    await expect(setBotAutonomy('bot/1', true)).resolves.toEqual({ autonomous: true });

    expect(fetchMock.mock.calls.map(call => call[0])).toEqual([
      '/api/v1/bots/bot%2F1/capabilities',
      '/api/v1/bots/bot%2F1/capabilities/deny',
      '/api/v1/bots/bot%2F1/capabilities/allow',
      '/api/v1/bots/bot%2F1/autonomy'
    ]);
    expect(JSON.parse(fetchMock.mock.calls[1][1].body as string)).toEqual({ capability: 'server.tool' });
    expect(JSON.parse(fetchMock.mock.calls[2][1].body as string)).toEqual({ capability: 'server.tool' });
    expect(JSON.parse(fetchMock.mock.calls[3][1].body as string)).toEqual({ autonomous: true });
  });
});


describe('health API', () => {
  it('returns the versioned local health response', async () => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(JSON.stringify({ version: 1, status: 'ok' }))));
    await expect(health()).resolves.toEqual({ version: 1, status: 'ok' });
  });

  it('surfaces an HTTP failure', async () => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response('', { status: 503 })));
    await expect(health()).rejects.toThrow('503');
  });

  it('uses a relative base by default and prefixes an explicit origin once', async () => {
    const fetchMock = vi.fn().mockImplementation(() => new Response(JSON.stringify({ version: 1, status: 'ok' })));
    vi.stubGlobal('fetch', fetchMock);

    await health();
    await health('http://127.0.0.1:4173/');

    expect(fetchMock.mock.calls.map(call => call[0])).toEqual([
      '/api/v1/healthz',
      'http://127.0.0.1:4173/api/v1/healthz'
    ]);
  });

  it('sends a backend secret reference rather than a provider key', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify({ id: 'c1', name: 'Local', base_url: 'http://127.0.0.1:1/v1', authentication_configured: true }), { status: 201 }));
    vi.stubGlobal('fetch', fetchMock);
    await saveConnection({ name: 'Local', base_url: 'http://127.0.0.1:1/v1', api_key_env: 'LOCAL_KEY' });
    const body = JSON.parse(fetchMock.mock.calls[0][1].body as string);
    expect(body.api_key_env).toBe('LOCAL_KEY');
    expect(body.api_key).toBeUndefined();
  });
});

describe('generation event stream', () => {
  it('delivers an event with an unknown kind without rejecting it', async () => {
    const event = {
      version: 1,
      run_id: 'run-1',
      sequence: 1,
      event: { type: 'future_event', detail: 'fixture' }
    };
    const fetchMock = vi.fn().mockResolvedValue(new Response('data: ' + JSON.stringify(event) + '\n\n'));
    const onEvent = vi.fn();
    vi.stubGlobal('fetch', fetchMock);

    await expect(streamRunEvents('run-1', 0, new AbortController().signal, onEvent)).resolves.toBe(1);

    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/runs/run-1/events?after=0');
    expect(onEvent).toHaveBeenCalledWith(event);
  });
});

describe('conversation list request', () => {
  it('asks for the first-slice cap and the archive flag', async () => {
    const fetchMock = vi.fn().mockImplementation(() => Promise.resolve(new Response(JSON.stringify([]))));
    vi.stubGlobal('fetch', fetchMock);
    await conversations(true);
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/conversations?include_archived=true&limit=100');
    await conversations();
    expect(fetchMock.mock.calls[1][0]).toBe('/api/v1/conversations?include_archived=false&limit=100');
  });
});

describe('conversation deletion', () => {
  it('keeps derived memories by default', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal('fetch', fetchMock);
    await deleteConversation('conversation/1');
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/conversations/conversation%2F1?delete_derived_memories=false');
  });

  it('passes the explicit derived-memory deletion option', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal('fetch', fetchMock);
    await deleteConversation('conversation-1', true);
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/conversations/conversation-1?delete_derived_memories=true');
  });
});

describe('memory API', () => {
  it('encodes list filters', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify([])));
    vi.stubGlobal('fetch', fetchMock);
    await memories({ q: 'dark mode', scope: 'project', folder_id: 'folder 1', status: 'active', pinned: true, cold: true, limit: 25, offset: 50 });
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/memories?q=dark+mode&scope=project&folder_id=folder+1&status=active&pinned=true&cold=true&limit=25&offset=50');
  });

  it('creates memory with the typed payload', async () => {
    const created = { id: 'm1', title: 'Time zone' };
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify(created), { status: 201 }));
    vi.stubGlobal('fetch', fetchMock);
    await expect(createMemory({
      scope: 'global',
      kind: 'fact',
      title: 'Time zone',
      content: 'The owner works in UTC.',
      origin: 'manual'
    })).resolves.toEqual(created);
    expect(fetchMock.mock.calls[0][1].method).toBe('POST');
    expect(JSON.parse(fetchMock.mock.calls[0][1].body as string)).toEqual({
      scope: 'global',
      kind: 'fact',
      title: 'Time zone',
      content: 'The owner works in UTC.',
      origin: 'manual'
    });
  });

  it('clears project memory with an explicit target', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify({ cleared: 3 })));
    vi.stubGlobal('fetch', fetchMock);
    await expect(clearMemories('project', 'folder-1')).resolves.toEqual({ cleared: 3 });
    expect(JSON.parse(fetchMock.mock.calls[0][1].body as string)).toEqual({ scope: 'project', folder_id: 'folder-1' });
  });

  it('keeps the unfiltered memory status request available without arguments', async () => {
    const status = {
      memory_enabled: true,
      auto_capture: true,
      sensitive_auto_capture: false,
      global_items: 4,
      project_items: 2,
      jobs: { queued: 1, running: 0, failed: 0, done: 7, cancelled: 0 }
    };
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify(status)));
    vi.stubGlobal('fetch', fetchMock);
    await expect(memoryStatus()).resolves.toEqual(status);
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/memories/status');
    expect(fetchMock.mock.calls[0][1].headers.Accept).toBe('application/json');
  });

  it('requests global memory status explicitly', async () => {
    const status = { memory_enabled: true, global_items: 4 };
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify(status)));
    vi.stubGlobal('fetch', fetchMock);

    await expect(memoryStatus({ scope: 'global' })).resolves.toEqual(status);
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/memories/status?scope=global');
  });

  it('requests project memory status for the selected folder', async () => {
    const status = { memory_enabled: true, project_items: 2 };
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify(status)));
    vi.stubGlobal('fetch', fetchMock);

    await expect(memoryStatus({ scope: 'project', folder_id: 'folder/1' })).resolves.toEqual(status);
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/memories/status?scope=project&folder_id=folder%2F1');
  });
  it('sends the M014 cold lifecycle patch as JSON', async () => {
    const updated = { id: 'memory/1', cold: true };
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify(updated)));
    vi.stubGlobal('fetch', fetchMock);

    await expect(updateMemory('memory/1', { cold: true })).resolves.toEqual(updated);
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/memories/memory%2F1');
    expect(fetchMock.mock.calls[0][1].method).toBe('PATCH');
    expect(JSON.parse(fetchMock.mock.calls[0][1].body as string)).toEqual({ cold: true });
  });

  it('sends bulk proposal ids and loads expiry fields from the expired filter', async () => {
    const expired = { pending: 0, proposals: [{ id: 'p1', expires_at_ms: 100, stale_reason: 'target_missing' }] };
    const fetchMock = vi.fn()
      .mockResolvedValueOnce(new Response(JSON.stringify({ applied: 2 })))
      .mockResolvedValueOnce(new Response(JSON.stringify({ rejected: 1 })))
      .mockResolvedValueOnce(new Response(JSON.stringify(expired)));
    vi.stubGlobal('fetch', fetchMock);

    await expect(bulkApplyMemoryProposals('bot/1', ['p1', 'p2'])).resolves.toEqual({ applied: 2 });
    await expect(bulkRejectMemoryProposals('bot/1', ['p3'])).resolves.toEqual({ rejected: 1 });
    await expect(botMemoryProposals('bot/1', 'expired')).resolves.toEqual(expired);

    expect(fetchMock.mock.calls.map(call => call[0])).toEqual([
      '/api/v1/bots/bot%2F1/memory-proposals/bulk-apply',
      '/api/v1/bots/bot%2F1/memory-proposals/bulk-reject',
      '/api/v1/bots/bot%2F1/memory-proposals?status=expired'
    ]);
    expect(fetchMock.mock.calls.slice(0, 2).map(call => call[1].method)).toEqual(['POST', 'POST']);
    expect(JSON.parse(fetchMock.mock.calls[0][1].body as string)).toEqual({
      ids: ['p1', 'p2'],
      confirm_protected: false
    });
    expect(JSON.parse(fetchMock.mock.calls[1][1].body as string)).toEqual({ ids: ['p3'] });
  });

  it('sends explicit protected confirmation for a bulk apply', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify({ applied: 1 })));
    vi.stubGlobal('fetch', fetchMock);

    await expect(bulkApplyMemoryProposals('bot/1', ['p1'], true)).resolves.toEqual({ applied: 1 });
    expect(JSON.parse(fetchMock.mock.calls[0][1].body as string)).toEqual({
      ids: ['p1'],
      confirm_protected: true
    });
  });

  it('accepts the additive wake_scheduled answer result', async () => {
    const result = { answered: true, wake_scheduled: false };
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify(result)));
    vi.stubGlobal('fetch', fetchMock);

    await expect(answerQuestion('question-1', [
      { question_id: 'q1', option_id: null, text: 'continue', skipped: false }
    ])).resolves.toEqual(result);
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/questions/question-1/answer');
    expect(JSON.parse(fetchMock.mock.calls[0][1].body as string)).toEqual({
      answers: [{ question_id: 'q1', option_id: null, text: 'continue', skipped: false }]
    });
  });
});

describe('project memory mode API', () => {
  it('patches a project memory mode and returns the updated folder', async () => {
    const folder = { id: 'folder-1', name: 'Alpha', created_at_ms: 1000, memory_mode: 'inherit_global' };
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify(folder)));
    vi.stubGlobal('fetch', fetchMock);
    await expect(updateFolder('folder/1', { memory_mode: 'inherit_global' })).resolves.toEqual(folder);
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/folders/folder%2F1');
    expect(fetchMock.mock.calls[0][1].method).toBe('PATCH');
    expect(JSON.parse(fetchMock.mock.calls[0][1].body as string)).toEqual({ memory_mode: 'inherit_global' });
  });
});

describe('app settings API', () => {
  const settings: AppSettings = {
    web_search_enabled: true,
    memory_enabled: true,
    memory_auto_capture: true,
    memory_sensitive_auto_capture: false,
    web_search_max_tier: 'thorough',
    web_search_standard_deadline_seconds: 180,
    web_search_thorough_deadline_seconds: 600,
    deep_research_deadline_seconds: 1200,
    web_search_subagent_enabled: true,
    web_search_subagent_model: '',
    web_search_subagent_max_global: 10,
    web_search_subagent_max_per_run: 3
  };

  it('patches automatic capture settings independently', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify(settings)));
    vi.stubGlobal('fetch', fetchMock);
    await expect(updateAppSettings({
      memory_auto_capture: true,
      memory_sensitive_auto_capture: false
    })).resolves.toEqual(settings);
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/settings');
    expect(fetchMock.mock.calls[0][1].method).toBe('PATCH');
    expect(JSON.parse(fetchMock.mock.calls[0][1].body as string)).toEqual({
      memory_auto_capture: true,
      memory_sensitive_auto_capture: false
    });
  });

  it('patches research depth settings', async () => {
    const updated: AppSettings = {
      ...settings,
      web_search_max_tier: 'standard',
      web_search_standard_deadline_seconds: 240,
      web_search_thorough_deadline_seconds: 900
    };
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify(updated)));
    vi.stubGlobal('fetch', fetchMock);
    await expect(updateAppSettings({
      web_search_max_tier: 'standard',
      web_search_standard_deadline_seconds: 240,
      web_search_thorough_deadline_seconds: 900
    })).resolves.toEqual(updated);
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/settings');
    expect(fetchMock.mock.calls[0][1].method).toBe('PATCH');
    expect(JSON.parse(fetchMock.mock.calls[0][1].body as string)).toEqual({
      web_search_max_tier: 'standard',
      web_search_standard_deadline_seconds: 240,
      web_search_thorough_deadline_seconds: 900
    });
  });

  it('patches search recovery settings independently', async () => {
    const updated: AppSettings = {
      ...settings,
      web_search_degraded_fallback: false,
      web_search_allow_unlisted_fetch: false
    };
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify(updated)));
    vi.stubGlobal('fetch', fetchMock);
    await expect(updateAppSettings({
      web_search_degraded_fallback: false,
      web_search_allow_unlisted_fetch: false
    })).resolves.toEqual(updated);
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/settings');
    expect(fetchMock.mock.calls[0][1].method).toBe('PATCH');
    expect(JSON.parse(fetchMock.mock.calls[0][1].body as string)).toEqual({
      web_search_degraded_fallback: false,
      web_search_allow_unlisted_fetch: false
    });
  });

  it('patches search subagent settings', async () => {
    const updated: AppSettings = {
      ...settings,
      web_search_subagent_enabled: false,
      web_search_subagent_model: 'connection-1:model-2'
    };
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify(updated)));
    vi.stubGlobal('fetch', fetchMock);
    await expect(updateAppSettings({
      web_search_subagent_enabled: false,
      web_search_subagent_model: 'connection-1:model-2'
    })).resolves.toEqual(updated);
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/settings');
    expect(fetchMock.mock.calls[0][1].method).toBe('PATCH');
    expect(JSON.parse(fetchMock.mock.calls[0][1].body as string)).toEqual({
      web_search_subagent_enabled: false,
      web_search_subagent_model: 'connection-1:model-2'
    });
  });

  it('patches search subagent concurrency limits', async () => {
    const updated: AppSettings = {
      ...settings,
      web_search_subagent_max_global: 20,
      web_search_subagent_max_per_run: 5
    };
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify(updated)));
    vi.stubGlobal('fetch', fetchMock);
    await expect(updateAppSettings({
      web_search_subagent_max_global: 20,
      web_search_subagent_max_per_run: 5
    })).resolves.toEqual(updated);
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/settings');
    expect(fetchMock.mock.calls[0][1].method).toBe('PATCH');
    expect(JSON.parse(fetchMock.mock.calls[0][1].body as string)).toEqual({
      web_search_subagent_max_global: 20,
      web_search_subagent_max_per_run: 5
    });
  });
});

describe('conversation memory-off patch', () => {
  it('patches memory_enabled for a saved conversation', async () => {
    const conversation = {
      id: 'conversation-1',
      title: 'Kept locally',
      created_at_ms: 1,
      updated_at_ms: 2,
      selected_branch_id: 'branch-1',
      archived: false,
      pinned: false,
      folder_id: null,
      folder_name: null,
      memory_enabled: false
    };
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify(conversation)));
    vi.stubGlobal('fetch', fetchMock);
    await expect(patchConversation('conversation/1', { memory_enabled: false })).resolves.toEqual(conversation);
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/conversations/conversation%2F1');
    expect(fetchMock.mock.calls[0][1].method).toBe('PATCH');
    expect(JSON.parse(fetchMock.mock.calls[0][1].body as string)).toEqual({ memory_enabled: false });
  });
});

describe('plugin API', () => {
  const summary = {
    id: 'fixture',
    name: 'Fixture',
    url: 'http://127.0.0.1:4176/mcp',
    enabled: true,
    connected: true,
    tool_count: 1,
    last_error_class: null
  };

  it('lists plugins from the same-origin route', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify([summary])));
    vi.stubGlobal('fetch', fetchMock);
    await expect(plugins()).resolves.toEqual([summary]);
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/plugins');
  });

  it('adds a plugin with the required id, name, url and enabled flag', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify(summary), { status: 201 }));
    vi.stubGlobal('fetch', fetchMock);
    await addPlugin({ id: 'fixture', name: 'Fixture', url: summary.url, enabled: true });
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/plugins');
    expect(fetchMock.mock.calls[0][1]).toMatchObject({ method: 'POST' });
    expect(JSON.parse(fetchMock.mock.calls[0][1].body as string)).toEqual({
      id: 'fixture',
      name: 'Fixture',
      url: summary.url,
      enabled: true
    });
  });

  it('patches, tests and removes a plugin', async () => {
    const fetchMock = vi.fn()
      .mockResolvedValueOnce(new Response(JSON.stringify(summary)))
      .mockResolvedValueOnce(new Response(JSON.stringify(summary)))
      .mockResolvedValueOnce(new Response(null, { status: 204 }));
    vi.stubGlobal('fetch', fetchMock);
    await patchPlugin('fixture', { enabled: false });
    await testPlugin('fixture');
    await deletePlugin('fixture');
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/plugins/fixture');
    expect(fetchMock.mock.calls[0][1]).toMatchObject({ method: 'PATCH' });
    expect(fetchMock.mock.calls[1][0]).toBe('/api/v1/plugins/fixture/test');
    expect(fetchMock.mock.calls[1][1]).toMatchObject({ method: 'POST' });
    expect(fetchMock.mock.calls[2][0]).toBe('/api/v1/plugins/fixture');
    expect(fetchMock.mock.calls[2][1]).toMatchObject({ method: 'DELETE' });
  });

  it('reads the sanitized tool list', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify({
      plugin: summary,
      tools: [{ name: 'get_weather', namespaced_name: 'plugin__fixture__get_weather', description: '', input_schema: {}, visibility: ['model', 'app'], ui: { resource_id: 'r1', resource_uri: 'ui://fixture/weather', csp: { connect_domains: [] }, permissions: [] } }]
    })));
    vi.stubGlobal('fetch', fetchMock);
    const result = await pluginTools('fixture');
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/plugins/fixture/tools');
    expect(result.tools[0].namespaced_name).toBe('plugin__fixture__get_weather');
  });

  it('fetches a UI resource as text and enforces the client size cap', async () => {
    const fetchMock = vi.fn()
      .mockResolvedValueOnce(new Response('<!doctype html><p>weather</p>', { status: 200, headers: { 'Content-Type': 'text/plain' } }))
      .mockResolvedValueOnce(new Response('x'.repeat(600 * 1024), { status: 200 }));
    vi.stubGlobal('fetch', fetchMock);
    await expect(pluginUiResource('fixture', 'r1')).resolves.toBe('<!doctype html><p>weather</p>');
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/plugins/fixture/ui/r1');
    await expect(pluginUiResource('fixture', 'r1')).rejects.toMatchObject({ code: 'resource_too_large' });
  });

  it('calls a widget tool with source widget', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify({ content: [{ type: 'text', text: 'ok' }], structuredContent: { a: 1 }, isError: false })));
    vi.stubGlobal('fetch', fetchMock);
    const result = await callPluginTool('fixture', { tool: 'get_weather', arguments: { location: 'Berlin' }, source: 'widget' });
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/plugins/fixture/call');
    expect(JSON.parse(fetchMock.mock.calls[0][1].body as string)).toEqual({
      tool: 'get_weather',
      arguments: { location: 'Berlin' },
      source: 'widget'
    });
    expect(result.structuredContent).toEqual({ a: 1 });
  });

  it('creates a UI session for one resource URI', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify({
      token: 't', proxy_url: 'http://127.0.0.1:4175/sandbox.html?session=t',
      csp: { connectDomains: [] }, permissions: [], resource_uri: 'ui://fixture/weather',
      resource_id: 'r1', expires_at_ms: 1
    })));
    vi.stubGlobal('fetch', fetchMock);
    const session = await createPluginUiSession('fixture', 'ui://fixture/weather');
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/plugins/fixture/ui-session');
    expect(JSON.parse(fetchMock.mock.calls[0][1].body as string)).toEqual({ resource_uri: 'ui://fixture/weather' });
    expect(session.resource_id).toBe('r1');
  });

  it('releases a UI session on teardown', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal('fetch', fetchMock);
    await releasePluginUiSession('fixture', 'abc');
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/plugins/fixture/ui-session/abc');
    expect(fetchMock.mock.calls[0][1].method).toBe('DELETE');
  });

  it('PATCHes model_plugins with the conversation opt-in', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify({ id: 'c1' })));
    vi.stubGlobal('fetch', fetchMock);
    await patchConversation('c1', { model_plugins: true });
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/conversations/c1');
    expect(JSON.parse(fetchMock.mock.calls[0][1].body as string)).toEqual({ model_plugins: true });
  });
});

describe('coding runtime API', () => {
  it('reads the runtime status without a host path', async () => {
    const fetchMock = vi.fn().mockResolvedValue(
      new Response(JSON.stringify({
        supported: true,
        setup_state: 'ready',
        helper_version: '0.1.0',
        containerization_commit: '7723232',
        kernel_version: '6.18.56',
        initfs_version: '0.54.0',
        image_store_ok: true,
        active_helpers: 0,
        bytes: 1024,
        current: '0.1.0',
        versions: ['0.1.0'],
        issues: [],
        last_error: null,
        os_version: '26.6.2'
      }))
    );
    vi.stubGlobal('fetch', fetchMock);
    const status = await codingRuntime();
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/coding/runtime');
    expect(status.setup_state).toBe('ready');
    expect(JSON.stringify(status)).not.toContain('/Users/');
  });

  it('starts setup with a POST and no body', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify({ setup_state: 'updating' })));
    vi.stubGlobal('fetch', fetchMock);
    await codingRuntimeSetup();
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/coding/runtime/setup');
    expect(fetchMock.mock.calls[0][1].method).toBe('POST');
  });

  it('sends the rollback version as JSON', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify({ setup_state: 'not_installed' })));
    vi.stubGlobal('fetch', fetchMock);
    await codingRuntimeRollback('0.1.0');
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/coding/runtime/rollback');
    expect(JSON.parse(fetchMock.mock.calls[0][1].body as string)).toEqual({ version: '0.1.0' });
  });
});

describe('coding workspace API', () => {
  const workspace = {
    id: 'ws_1',
    title: 'Payments prototype',
    state: 'stopped',
    conversation_id: null,
    runtime_version: null,
    bytes: 2048,
    bytes_measured_at_ms: null,
    created_at_ms: 1,
    last_used_at_ms: 2,
    deleted_at_ms: null,
    last_error: null,
    active: false
  };

  it('lists workspaces with the include_deleted flag and no host path', async () => {
    const fetchMock = vi.fn().mockImplementation(() => Promise.resolve(
      new Response(JSON.stringify({ workspaces: [workspace] }))
    ));
    vi.stubGlobal('fetch', fetchMock);
    const list = await codingWorkspaces();
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/coding/workspaces?include_deleted=false');
    expect(list.workspaces[0].title).toBe('Payments prototype');
    expect(JSON.stringify(list)).not.toContain('/Users/');
    await codingWorkspaces(true);
    expect(fetchMock.mock.calls[1][0]).toBe('/api/v1/coding/workspaces?include_deleted=true');
  });

  it('creates a workspace without a path field', async () => {
    const fetchMock = vi.fn().mockImplementation(() => Promise.resolve(
      new Response(JSON.stringify(workspace), { status: 201 })
    ));
    vi.stubGlobal('fetch', fetchMock);
    await createCodingWorkspace({ title: 'Payments prototype' });
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/coding/workspaces');
    expect(fetchMock.mock.calls[0][1].method).toBe('POST');
    expect(JSON.parse(fetchMock.mock.calls[0][1].body as string)).toEqual({ title: 'Payments prototype' });
    await createCodingWorkspace();
    expect(JSON.parse(fetchMock.mock.calls[1][1].body as string)).toEqual({});
  });

  it('reads, starts, stops, measures and probes one workspace', async () => {
    const fetchMock = vi.fn().mockImplementation(() => Promise.resolve(
      new Response(JSON.stringify(workspace))
    ));
    vi.stubGlobal('fetch', fetchMock);
    await codingWorkspace('ws 1');
    await startCodingWorkspace('ws 1');
    await stopCodingWorkspace('ws 1');
    await measureCodingWorkspace('ws 1');
    await probeCodingWorkspace('ws 1');
    expect(fetchMock.mock.calls.map(call => call[0])).toEqual([
      '/api/v1/coding/workspaces/ws%201',
      '/api/v1/coding/workspaces/ws%201/start',
      '/api/v1/coding/workspaces/ws%201/stop',
      '/api/v1/coding/workspaces/ws%201/measure',
      '/api/v1/coding/workspaces/ws%201/probe'
    ]);
    expect(fetchMock.mock.calls[0][1].method).toBeUndefined();
    expect(fetchMock.mock.calls.slice(1).every(call => call[1].method === 'POST')).toBe(true);
  });

  it('deletes a workspace and reports the tombstone', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify({ deleted: true })));
    vi.stubGlobal('fetch', fetchMock);
    await expect(deleteCodingWorkspace('ws_1')).resolves.toEqual({ deleted: true });
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/coding/workspaces/ws_1');
    expect(fetchMock.mock.calls[0][1].method).toBe('DELETE');
  });

  it('lists files with an encoded relative path', async () => {
    const files = {
      path: 'project',
      entries: [{ name: 'node_modules', kind: 'dir', bytes: 0, modified_at_ms: null }],
      truncated: false
    };
    const fetchMock = vi.fn().mockImplementation(() => Promise.resolve(
      new Response(JSON.stringify(files))
    ));
    vi.stubGlobal('fetch', fetchMock);
    const listing = await codingWorkspaceFiles('ws_1', 'project');
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/coding/workspaces/ws_1/files?path=project');
    expect(listing.entries[0].kind).toBe('dir');
    await codingWorkspaceFiles('ws_1');
    expect(fetchMock.mock.calls[1][0]).toBe('/api/v1/coding/workspaces/ws_1/files?path=');
  });

  it('deletes relative file paths and surfaces per-path failures', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify({
      deleted: ['dist'],
      failed: [{ path: '../etc', code: 'invalid_workspace_path' }]
    })));
    vi.stubGlobal('fetch', fetchMock);
    const result = await deleteCodingWorkspaceFiles('ws_1', ['dist', '../etc']);
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/coding/workspaces/ws_1/files');
    expect(fetchMock.mock.calls[0][1].method).toBe('DELETE');
    expect(JSON.parse(fetchMock.mock.calls[0][1].body as string)).toEqual({ paths: ['dist', '../etc'] });
    expect(result.failed[0].code).toBe('invalid_workspace_path');
  });

  it('reads the storage summary', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify({ live: 2, running: 1, deleted: 1, bytes: 4096 })));
    vi.stubGlobal('fetch', fetchMock);
    await expect(codingWorkspaceStorage()).resolves.toEqual({ live: 2, running: 1, deleted: 1, bytes: 4096 });
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/coding/workspaces/storage');
  });

  it('sends the workspace limits in the settings patch', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify({
      web_search_enabled: true,
      coding_workspace_ttl_days: 30
    })));
    vi.stubGlobal('fetch', fetchMock);
    await updateAppSettings({ coding_workspace_ttl_days: 30, coding_max_workspaces: 4 });
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/settings');
    expect(JSON.parse(fetchMock.mock.calls[0][1].body as string)).toEqual({
      coding_workspace_ttl_days: 30,
      coding_max_workspaces: 4
    });
  });

  it('sends the CodeGG delegation settings in the settings patch', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify({
      web_search_enabled: true,
      coding_model: 'c1::model',
      coding_agent: 'build',
      coding_network_mode: 'proxy',
      coding_proxy_url: 'https://proxy.example',
      coding_turn_timeout_seconds: 1800,
      coding_max_calls_per_run: 3
    })));
    vi.stubGlobal('fetch', fetchMock);
    await updateAppSettings({
      coding_model: 'c1::model',
      coding_agent: 'build',
      coding_network_mode: 'proxy',
      coding_proxy_url: 'https://proxy.example',
      coding_turn_timeout_seconds: 1800,
      coding_max_calls_per_run: 3
    });
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/settings');
    expect(JSON.parse(fetchMock.mock.calls[0][1].body as string)).toEqual({
      coding_model: 'c1::model',
      coding_agent: 'build',
      coding_network_mode: 'proxy',
      coding_proxy_url: 'https://proxy.example',
      coding_turn_timeout_seconds: 1800,
      coding_max_calls_per_run: 3
    });
  });
});

describe('coding artifact API', () => {
  it('creates a preview grant with POST and returns the relative URL', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(
      JSON.stringify({ url: '/preview/token/', origin: 'http://127.0.0.1:4175', expires_at_ms: 1_900_000_000_000 })
    ));
    vi.stubGlobal('fetch', fetchMock);
    await expect(codingArtifactPreview('art/1')).resolves.toEqual({
      url: '/preview/token/',
      origin: 'http://127.0.0.1:4175',
      expires_at_ms: 1_900_000_000_000
    });
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/coding/artifacts/art%2F1/preview');
    expect(fetchMock.mock.calls[0][1].method).toBe('POST');
  });

  it('removes an artifact from chat with DELETE', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal('fetch', fetchMock);
    await expect(removeCodingArtifact('art_1')).resolves.toBeUndefined();
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/coding/artifacts/art_1');
    expect(fetchMock.mock.calls[0][1].method).toBe('DELETE');
  });

  it('reads one Library asset for the focus query', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(
      JSON.stringify({ id: 'lib_1', title: 'Pizza Flappy Bird' })
    ));
    vi.stubGlobal('fetch', fetchMock);
    await expect(libraryAsset('lib/1')).resolves.toEqual({ id: 'lib_1', title: 'Pizza Flappy Bird' });
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/library/assets/lib%2F1');
  });
});

describe('conversation context and archive API', () => {
  it('encodes conversation path segments and optional branch query values', async () => {
    const fetchMock = vi.fn()
      .mockResolvedValueOnce(new Response(JSON.stringify({
        conversation_id: 'chat/1', branch_id: 'branch 2', measure: 'composed', source: 'last_run',
        bytes: 43008, cap_bytes: 98304, live_messages: 2, archived_messages: 4,
        background_branch_id: null, background_messages: 0
      })))
      .mockResolvedValueOnce(new Response(JSON.stringify({
        conversation_id: 'chat/1', branch_id: 'branch/3', messages: []
      })));
    vi.stubGlobal('fetch', fetchMock);

    await conversationContext('chat/1', 'branch 2');
    await conversationArchived('chat/1', 'branch/3');

    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/conversations/chat%2F1/context?branch_id=branch%202');
    expect(fetchMock.mock.calls[1][0]).toBe('/api/v1/conversations/chat%2F1/archived?branch_id=branch%2F3');
  });
});

describe('bot context preview request', () => {
  it('encodes the bot id and passes the optional branch id', async () => {
    const fetchMock = vi.fn().mockImplementation(() =>
      Promise.resolve(
        new Response(JSON.stringify({ bot_id: 'bot/1', context_profile: 'chat' }))
      )
    );
    vi.stubGlobal('fetch', fetchMock);

    await botContextPreview('bot/1', 'branch 2');
    await botContextPreview('b1');

    expect(fetchMock.mock.calls[0][0]).toBe(
      '/api/v1/bots/bot%2F1/context-preview?branch_id=branch%202'
    );
    expect(fetchMock.mock.calls[1][0]).toBe('/api/v1/bots/b1/context-preview');
  });
});

describe('workspace change stream', () => {
  class FakeEventSource {
    static instances: FakeEventSource[] = [];
    closed = false;
    readonly listeners = new Map<string, Array<(event: { data?: string }) => void>>();
    constructor(readonly url: string) {
      FakeEventSource.instances.push(this);
    }
    addEventListener(type: string, listener: (event: { data?: string }) => void): void {
      const current = this.listeners.get(type) ?? [];
      current.push(listener);
      this.listeners.set(type, current);
    }
    removeEventListener(type: string, listener: (event: { data?: string }) => void): void {
      this.listeners.set(type, (this.listeners.get(type) ?? []).filter(entry => entry !== listener));
    }
    close(): void {
      this.closed = true;
    }
    emit(type: string, event: { data?: string } = {}): void {
      for (const listener of this.listeners.get(type) ?? []) listener(event);
    }
  }

  it('refetches through the change path after the stream reconnects', () => {
    FakeEventSource.instances = [];
    vi.stubGlobal('EventSource', FakeEventSource);
    const scopes: string[] = [];
    const unsubscribe = subscribeToWorkspaceEvents(scope => scopes.push(scope));
    const source = FakeEventSource.instances[0];
    expect(source.url).toBe('/api/v1/notifications/events');

    // The first open follows the boot load; it does not repeat it.
    source.emit('open');
    expect(scopes).toEqual([]);

    source.emit('changed', { data: JSON.stringify({ scope: 'notifications' }) });
    expect(scopes).toEqual(['notifications']);

    // A dropped stream has no replay: the open after the failure refetches
    // the durable lists through the same workspace-change path.
    source.emit('error');
    source.emit('open');
    expect(scopes).toEqual(['notifications', 'tasks']);

    // Only the open that follows a failure refetches.
    source.emit('open');
    expect(scopes).toEqual(['notifications', 'tasks']);

    unsubscribe();
    expect(source.closed).toBe(true);
    source.emit('open');
    expect(scopes).toEqual(['notifications', 'tasks']);
  });
});
