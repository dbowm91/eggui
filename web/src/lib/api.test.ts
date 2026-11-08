import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  ApiRequestError,
  addPlugin,
  callPluginTool,
  cancelIncognitoRun,
  clearMemories,
  createIncognitoSession,
  createMemory,
  createPluginUiSession,
  deleteConversation,
  deleteIncognitoSession,
  deletePlugin,
  health,
  memories,
  memoryStatus,
  patchConversation,
  patchPlugin,
  pluginTools,
  pluginUiResource,
  plugins,
  releasePluginUiSession,
  saveConnection,
  startIncognitoRun,
  streamIncognitoEvents,
  testPlugin,
  updateAppSettings,
  updateFolder,
  type AppSettings
} from './api';

afterEach(() => vi.unstubAllGlobals());

describe('health API', () => {
  it('returns the versioned local health response', async () => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(JSON.stringify({ version: 1, status: 'ok' }))));
    await expect(health()).resolves.toEqual({ version: 1, status: 'ok' });
  });

  it('surfaces an HTTP failure', async () => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response('', { status: 503 })));
    await expect(health()).rejects.toThrow('503');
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
    await memories({ q: 'dark mode', scope: 'project', folder_id: 'folder 1', status: 'active', pinned: true, limit: 25, offset: 50 });
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/memories?q=dark+mode&scope=project&folder_id=folder+1&status=active&pinned=true&limit=25&offset=50');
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

  it('loads the bounded memory status overview', async () => {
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

describe('incognito API', () => {
  const limits = {
    max_sessions: 8,
    max_input_bytes: 1048576,
    max_output_bytes: 2097152,
    idle_ttl_ms: 1800000,
    absolute_ttl_ms: 14400000
  };

  it('creates a session and returns its limits', async () => {
    const session = { session_id: 'session-1', expires_at_ms: 10_000, limits };
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify(session)));
    vi.stubGlobal('fetch', fetchMock);
    await expect(createIncognitoSession()).resolves.toEqual(session);
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/incognito/sessions');
    expect(fetchMock.mock.calls[0][1].method).toBe('POST');
    expect(fetchMock.mock.calls[0][1].body).toBe('{}');
  });

  it('starts a run with the selected model and encodes the session id', async () => {
    const run = { run_id: 'run-1', sequence: 0 };
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify(run)));
    vi.stubGlobal('fetch', fetchMock);
    await expect(startIncognitoRun('session/1', {
      prompt: 'hello',
      model_connection_id: 'connection-1',
      model_id: 'model-1'
    })).resolves.toEqual(run);
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/incognito/sessions/session%2F1/runs');
    expect(JSON.parse(fetchMock.mock.calls[0][1].body as string)).toEqual({
      prompt: 'hello',
      model_connection_id: 'connection-1',
      model_id: 'model-1'
    });
  });

  it('cancels and deletes a session', async () => {
    const fetchMock = vi.fn()
      .mockResolvedValueOnce(new Response(JSON.stringify({ cancelled: true })))
      .mockResolvedValueOnce(new Response(null, { status: 204 }));
    vi.stubGlobal('fetch', fetchMock);
    await expect(cancelIncognitoRun('session-1')).resolves.toEqual({ cancelled: true });
    await expect(deleteIncognitoSession('session-1')).resolves.toBeUndefined();
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/incognito/sessions/session-1/cancel');
    expect(fetchMock.mock.calls[0][1].method).toBe('POST');
    expect(fetchMock.mock.calls[1][0]).toBe('/api/v1/incognito/sessions/session-1');
    expect(fetchMock.mock.calls[1][1].method).toBe('DELETE');
  });

  it('streams incognito events from a cursor', async () => {
    const first = { version: 1, run_id: 'run-1', sequence: 1, event: { type: 'text_delta', text: 'hi' } };
    const second = { version: 1, run_id: 'run-1', sequence: 2, event: { type: 'completed', finish_reason: 'stop' } };
    const frames = `id: 1\ndata: ${JSON.stringify(first)}\n\nid: 2\ndata: ${JSON.stringify(second)}\n\n`;
    const body = new ReadableStream<Uint8Array>({
      start(controller) {
        controller.enqueue(new TextEncoder().encode(frames));
        controller.close();
      }
    });
    const fetchMock = vi.fn().mockResolvedValue(new Response(body, { status: 200 }));
    vi.stubGlobal('fetch', fetchMock);
    const received: unknown[] = [];
    await expect(streamIncognitoEvents('session-1', 0, new AbortController().signal, event => received.push(event)))
      .resolves.toBe(2);
    expect(received).toEqual([first, second]);
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/incognito/sessions/session-1/events?after=0');
    expect(fetchMock.mock.calls[0][1].headers.Accept).toBe('text/event-stream');
  });

  it('surfaces a gone session without leaking the session id', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify({
      version: 1,
      code: 'incognito_session_not_found',
      message: 'That incognito session is no longer available.'
    }), { status: 404 }));
    vi.stubGlobal('fetch', fetchMock);
    let thrown: unknown;
    try {
      await streamIncognitoEvents('secret-session-id', 0, new AbortController().signal, () => {});
    } catch (cause) {
      thrown = cause;
    }
    expect(thrown).toBeInstanceOf(ApiRequestError);
    expect((thrown as ApiRequestError).status).toBe(404);
    expect((thrown as ApiRequestError).code).toBe('incognito_session_not_found');
    expect((thrown as Error).message).not.toContain('secret-session-id');
  });

  it('surfaces the bounded session limit error', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify({
      version: 1,
      code: 'incognito_session_limit',
      message: 'Close an incognito chat before starting another.'
    }), { status: 429 }));
    vi.stubGlobal('fetch', fetchMock);
    await expect(createIncognitoSession()).rejects.toMatchObject({
      status: 429,
      code: 'incognito_session_limit'
    });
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
