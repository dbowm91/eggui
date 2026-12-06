import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('./api', async importOriginal => {
  const actual = await importOriginal<typeof import('./api')>();
  return {
    ...actual,
    plugins: vi.fn(),
    addPlugin: vi.fn(),
    patchPlugin: vi.fn(),
    deletePlugin: vi.fn(),
    testPlugin: vi.fn(),
    pluginTools: vi.fn(),
    pluginUiResource: vi.fn(),
    createPluginUiSession: vi.fn(),
    callPluginTool: vi.fn(),
    latestRun: vi.fn(),
    getDraft: vi.fn(),
    patchConversation: vi.fn(),
    conversations: vi.fn(),
    conversation: vi.fn(),
    conversationWidgetSnapshots: vi.fn(),
    conversationEvidence: vi.fn(),
    streamRunEvents: vi.fn()
  };
});

import * as api from './api';
import { app } from './app-state.svelte';
import { clearWidgetConsent, installWidgetBridgeHandlers, type WidgetBridge } from './plugin-bridge';
import type { Conversation, ConversationDetail, PluginCallResult, PluginSummary, Run } from './api';

const summary = (overrides: Partial<PluginSummary> = {}): PluginSummary => ({
  id: 'fixture',
  name: 'Fixture',
  url: 'http://127.0.0.1:4176/mcp',
  enabled: true,
  connected: true,
  tool_count: 1,
  last_error_class: null,
  ...overrides
});

const conversation: ConversationDetail['conversation'] = {
  id: 'c1',
  title: 'Plugin chat',
  created_at_ms: 1,
  updated_at_ms: 1,
  selected_branch_id: 'b1',
  archived: false,
  pinned: false,
  folder_id: null,
  folder_name: null,
  page_id: null,
  instructions: null,
  memory_enabled: true,
  model_plugins: true,
  model_ui: true,
  model_web_search: true
};

const detail: ConversationDetail = { conversation, messages: [], branches: [] };

const run: Run = {
  id: 'run-1',
  conversation_id: 'c1',
  branch_id: 'b1',
  parent_message_id: null,
  model_connection_id: 'conn',
  model_id: 'model',
  status: 'streaming',
  last_sequence: 0,
  partial_text: '',
  partial_reasoning: '',
  created_at_ms: 1,
  updated_at_ms: 1
};

beforeEach(() => {
  vi.mocked(api.conversations).mockResolvedValue([]);
  vi.mocked(api.conversation).mockResolvedValue(detail);
  vi.mocked(api.conversationWidgetSnapshots).mockResolvedValue([]);
  vi.mocked(api.conversationEvidence).mockResolvedValue([]);
  vi.mocked(api.latestRun).mockResolvedValue(null);
  vi.mocked(api.getDraft).mockResolvedValue(null);
  vi.mocked(api.patchConversation).mockResolvedValue(conversation);
  clearWidgetConsent();
  app.plugins = [];
  app.pluginsLoaded = false;
  app.pluginsError = '';
  app.liveWidgets = [];
  app.liveText = '';
  app.selectedConversationId = 'c1';
  app.conversationDetail = detail;
});

afterEach(() => {
  clearWidgetConsent();
  vi.restoreAllMocks();
  app.plugins = [];
  app.liveWidgets = [];
  app.activeRun = null;
});

describe('plugin state', () => {
  it('loads, adds, updates, tests and removes plugins', async () => {
    vi.mocked(api.plugins).mockResolvedValue([summary()]);
    await app.loadPlugins();
    expect(app.plugins).toHaveLength(1);
    expect(app.pluginsLoaded).toBe(true);
    expect(app.enabledPlugins.map(plugin => plugin.id)).toEqual(['fixture']);
    expect(app.connectedPluginCount).toBe(1);
    expect(app.findPlugin('fixture')?.name).toBe('Fixture');

    vi.mocked(api.addPlugin).mockResolvedValue(summary({ id: 'second', name: 'Second' }));
    vi.mocked(api.plugins).mockResolvedValue([summary(), summary({ id: 'second', name: 'Second', enabled: false })]);
    const created = await app.addPlugin({ id: 'second', name: 'Second', url: summary().url, enabled: true });
    expect(created?.id).toBe('second');
    expect(vi.mocked(api.addPlugin)).toHaveBeenCalledWith({ id: 'second', name: 'Second', url: summary().url, enabled: true });

    vi.mocked(api.patchPlugin).mockResolvedValue(summary({ enabled: false }));
    await app.updatePlugin('fixture', { enabled: false });
    expect(vi.mocked(api.patchPlugin)).toHaveBeenCalledWith('fixture', { enabled: false });

    vi.mocked(api.testPlugin).mockResolvedValue(summary({ tool_count: 2 }));
    const tested = await app.testPlugin('fixture');
    expect(tested?.tool_count).toBe(2);

    vi.mocked(api.deletePlugin).mockResolvedValue();
    vi.mocked(api.plugins).mockResolvedValue([]);
    await expect(app.removePlugin('fixture')).resolves.toBe(true);
    expect(app.plugins).toEqual([]);
  });

  it('surfaces a bounded plugin error instead of throwing', async () => {
    vi.mocked(api.plugins).mockRejectedValue(new api.ApiRequestError(503, 'plugin_unavailable', 'The plugin registry is unavailable.'));
    await app.loadPlugins();
    expect(app.pluginsError).toBe('The plugin registry is unavailable.');
    expect(app.plugins).toEqual([]);
  });

  it('PATCHes the per-conversation model_plugins opt-out', async () => {
    await app.toggleModelPlugins(false);
    expect(vi.mocked(api.patchConversation)).toHaveBeenCalledWith('c1', { model_plugins: false });
  });

  it('clears a chat-scoped widget tool approval when the conversation switches', async () => {
    const confirmCall = vi.fn(async () => 'chat' as const);
    const bridge = {} as WidgetBridge;
    const toolResult: PluginCallResult = { content: [], isError: false };
    installWidgetBridgeHandlers(bridge, {
      pluginId: 'fixture',
      pluginName: 'Fixture',
      conversationId: 'c1',
      widgetId: 'call_1',
      input: {},
      toolResult,
      callTool: vi.fn(async () => toolResult),
      confirmCall,
      openLink: vi.fn(() => ({} as Window)),
      linkOpened: vi.fn(),
      sendToChat: vi.fn(async () => true),
      setDisplayMode: vi.fn(),
      setHeight: vi.fn(),
      onTeardown: vi.fn(),
      log: vi.fn()
    });

    await bridge.oncalltool?.({ name: 'get_weather', arguments: {} });
    await bridge.oncalltool?.({ name: 'get_weather', arguments: {} });
    expect(confirmCall).toHaveBeenCalledTimes(1);

    await app.selectConversation('c2');
    expect(app.selectedConversationId).toBe('c2');

    await bridge.oncalltool?.({ name: 'get_weather', arguments: {} });
    expect(confirmCall).toHaveBeenCalledTimes(2);
  });

  it('exposes widget parts from a stored message', () => {
    const content = JSON.stringify([
      { type: 'text', text: 'Weather follows.' },
      {
        type: 'widget',
        widget_id: 'call_1',
        plugin_id: 'fixture',
        resource_uri: 'ui://fixture/weather',
        tool_call_id: 'call_1',
        tool_name: 'get_weather',
        input: { location: 'Berlin' },
        content_text: '18 C',
        structured_content: { temperature: 18 },
        meta: {},
        ui_meta: {}
      }
    ]);
    expect(app.messageWidgets(content).map(widget => widget.widget_id)).toEqual(['call_1']);
    expect(app.messageContent(content)).toBe('Weather follows.');
  });
});

describe('live widgets', () => {
  it('replays widget_ready events from an interrupted run without a tool call', async () => {
    vi.mocked(api.streamRunEvents).mockImplementation(async (_id, _after, _signal, onEvent) => {
      onEvent({
        version: 1,
        run_id: 'run-1',
        sequence: 1,
        event: {
          type: 'widget_ready',
          widget_id: 'call_replay',
          plugin_id: 'fixture',
          resource_uri: 'ui://fixture/weather',
          tool_call_id: 'call_replay',
          tool_name: 'get_weather',
          input: { location: 'Berlin' },
          content_text: '18 C',
          structured_content: { temperature: 18 },
          meta: {},
          ui_meta: {}
        }
      });
      onEvent({ version: 1, run_id: 'run-1', sequence: 2, event: { type: 'interrupted' } });
      return 2;
    });
    await app.replayRunWidgets('run-1');
    expect(app.liveWidgets.map(widget => widget.widget_id)).toEqual(['call_replay']);
    expect(vi.mocked(api.callPluginTool)).not.toHaveBeenCalled();
  });

  it('collects widget_ready events once and never appends them to assistant text', async () => {
    const live = {
      type: 'widget_ready' as const,
      widget_id: 'call_1',
      plugin_id: 'fixture',
      resource_uri: 'ui://fixture/weather',
      tool_call_id: 'call_1',
      tool_name: 'get_weather',
      input: { location: 'Berlin' },
      content_text: '18 C',
      structured_content: { temperature: 18 },
      meta: {},
      ui_meta: {}
    };
    vi.mocked(api.streamRunEvents).mockImplementation(async (_id, _after, _signal, onEvent) => {
      onEvent({ version: 1, run_id: 'run-1', sequence: 1, event: live });
      onEvent({ version: 1, run_id: 'run-1', sequence: 2, event: { ...live } });
      onEvent({ version: 1, run_id: 'run-1', sequence: 3, event: { type: 'text_delta', text: 'Done.' } });
      onEvent({ version: 1, run_id: 'run-1', sequence: 4, event: { type: 'completed', finish_reason: 'stop' } });
      return 4;
    });
    app.activeRun = run;
    await app.monitorRun(run);

    expect(app.liveWidgets.map(widget => widget.widget_id)).toEqual(['call_1']);
    expect(app.liveText).toContain('Done.');
    expect(app.liveText).not.toContain('get_weather');
    expect(app.activeRun?.status).toBe('completed');
  });
});
