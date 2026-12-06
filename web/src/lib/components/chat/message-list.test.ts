import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { tick } from 'svelte';
import MessageList from './MessageList.svelte';
import { app } from '../../app-state.svelte';
import { clearWidgetHtmlCache } from '../../widget-html-cache';
import * as api from '../../api';
import type {
  ConversationContext,
  ConversationDetail,
  Message,
  PluginSummary,
  PluginUiSession,
  Run,
  WidgetPart
} from '../../api';

vi.mock('@modelcontextprotocol/ext-apps/app-bridge', () => {
  class FakeAppBridge {
    connect = vi.fn(async () => {});
    close = vi.fn(async () => {});
    teardownResource = vi.fn(async () => ({}));
    sendSandboxResourceReady = vi.fn(async () => {});
    sendToolInput = vi.fn(async () => {});
    sendToolResult = vi.fn(async () => {});
    sendHostContextChange = vi.fn(() => {});
  }
  class FakePostMessageTransport {
    close = vi.fn(async () => {});
  }
  return {
    AppBridge: FakeAppBridge,
    PostMessageTransport: FakePostMessageTransport,
    buildAllowAttribute: () => ''
  };
});

vi.mock('../../plugin-bridge', async importOriginal => {
  const actual = await importOriginal<typeof import('../../plugin-bridge')>();
  return {
    ...actual,
    waitForSandboxProxyReady: vi.fn(async () => {}),
    installWidgetBridgeHandlers: vi.fn(() => ({
      initialized: Promise.resolve(),
      sendToolData: vi.fn(async () => {})
    })),
    startWidgetBridge: vi.fn(async () => {})
  };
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

const widget: WidgetPart = {
  type: 'widget',
  widget_id: 'call_1',
  plugin_id: 'fixture',
  resource_uri: 'ui://fixture/weather',
  tool_call_id: 'call_1',
  tool_name: 'get_weather',
  input: { location: 'Berlin' },
  content_text: '18 C and cloudy in Berlin.',
  structured_content: { temperature: 18, conditions: 'cloudy' },
  meta: {},
  ui_meta: { prefers_border: true }
};

const plugin: PluginSummary = {
  id: 'fixture',
  name: 'Fixture weather',
  url: 'http://127.0.0.1:4176/mcp',
  enabled: true,
  connected: true,
  tool_count: 1,
  last_error_class: null
};

const session: PluginUiSession = {
  token: 'session-token',
  proxy_url: 'http://127.0.0.1:4174/sandbox.html?session=test',
  csp: {},
  permissions: [],
  resource_uri: 'ui://fixture/weather',
  resource_id: 'fixture/weather',
  expires_at_ms: 1
};

const run: Run = {
  id: 'run-1',
  conversation_id: 'c1',
  branch_id: 'b1',
  parent_message_id: 'm-user',
  model_connection_id: 'conn',
  model_id: 'model',
  status: 'streaming',
  last_sequence: 0,
  partial_text: '',
  partial_reasoning: '',
  created_at_ms: 1,
  updated_at_ms: 1
};

function assistantMessage(contentJson: string, id = 'm-assistant'): Message {
  return {
    id,
    conversation_id: 'c1',
    branch_id: 'b1',
    parent_id: 'm-user',
    role: 'assistant',
    content_json: contentJson,
    created_at_ms: 2
  };
}

const storedContent = JSON.stringify([{ type: 'text', text: 'The weather is mild.' }, widget]);
const storedAssistant = assistantMessage(storedContent);

function detail(messages: Message[] = []): ConversationDetail {
  return { conversation, messages, branches: [] };
}

beforeEach(() => {
  app.plugins = [plugin];
  app.selectedConversationId = 'c1';
  app.conversationDetail = detail();
  app.effectiveContext = null;
  app.activeRun = null;
  app.liveText = '';
  app.liveReasoning = '';
  app.liveWidgets = [];
  app.runError = '';
  app.workEvents = [];
  app.runStartedAt = null;
  app.runFinishedAt = null;
  vi.spyOn(app, 'pluginWidgetSession').mockResolvedValue(session);
  vi.spyOn(app, 'pluginWidgetHtml').mockResolvedValue('<html><body></body></html>');
  vi.spyOn(app, 'releasePluginUiSession').mockResolvedValue();
  clearWidgetHtmlCache();
});

afterEach(() => {
  cleanup();
  app.plugins = [];
  app.conversationDetail = null;
  app.effectiveContext = null;
  app.activeRun = null;
  app.liveText = '';
  app.liveReasoning = '';
  app.liveWidgets = [];
  app.runError = '';
  app.workEvents = [];
  app.runStartedAt = null;
  app.runFinishedAt = null;
  clearWidgetHtmlCache();
  vi.restoreAllMocks();
});

describe('MessageList research details', () => {
  it('keeps research bundles and evidence gaps inside the collapsed Worked disclosure', async () => {
    const content = JSON.stringify([
      { type: 'text', text: 'Here is the concise answer.' },
      {
        type: 'research_bundle',
        bundle_id: 'bundle-1',
        question: 'What did the sources establish?',
        tier: 'standard',
        summary: 'Two reliable sources support the same conclusion.',
        claims: [],
        sources: [],
        coverage: [],
        gaps: [],
        source_count: 2,
        elapsed_ms: 1_250
      },
      { type: 'gaps', items: ['No independent replication was located.'] }
    ]);
    app.conversationDetail = detail([assistantMessage(content)]);

    const { container } = render(MessageList);
    const workPanel = container.querySelector('.work-panel') as HTMLDetailsElement | null;

    expect(container.querySelector('.message-bubble')?.textContent).toContain('Here is the concise answer.');
    expect(container.querySelector('.message-bundles')).toBeNull();
    expect(container.querySelector('.message-notice[aria-label="Evidence gaps"]')).toBeNull();
    expect(workPanel).not.toBeNull();
    expect(workPanel?.open).toBe(false);
    expect(workPanel?.querySelector('.research-bundle')).not.toBeNull();
    expect(workPanel?.querySelector('[aria-label="Evidence gaps"]')).not.toBeNull();

    await fireEvent.click(workPanel!.querySelector('summary')!);

    expect(workPanel?.open).toBe(true);
    expect(workPanel?.textContent).toContain('No independent replication was located.');
    expect(workPanel?.textContent).toContain('Two reliable sources support the same conclusion.');
  });
});

describe('MessageList archived transcript', () => {
  it('renders the summarized-prefix marker and opens a read-only archived transcript', async () => {
    const context: ConversationContext = {
      conversation_id: 'c1', branch_id: 'b1', measure: 'assembled', source: 'last_run',
      bytes: 1024, cap_bytes: 900 * 1024, max_message_bytes: 256 * 1024, live_messages: 1, archived_messages: 12,
      background_branch_id: null, background_messages: 0, summary_version: 2,
      summary_through_message_id: 'm-12', dream: null
    };
    app.effectiveContext = context;
    const archiveRequest = vi.spyOn(api, 'conversationArchived').mockResolvedValue({
      conversation_id: 'c1', branch_id: 'b1', messages: [{
        id: 'old-1', role: 'user', content_json: JSON.stringify([{ type: 'text', text: 'An archived question.' }]),
        created_at_ms: 1, archived_at_ms: 2
      }]
    });

    const { container } = render(MessageList);
    const marker = container.querySelector('.message-day[role="separator"]');
    expect(marker?.textContent).toContain('12 earlier turns summarized');

    await fireEvent.click(screen.getByRole('button', { name: 'View archived' }));
    const dialog = await screen.findByRole('dialog');
    expect(archiveRequest).toHaveBeenCalledWith('c1', 'b1');
    expect(within(dialog).getByRole('heading', { name: 'User' })).toBeTruthy();
    expect(within(dialog).getByText('An archived question.')).toBeTruthy();
    expect(container.querySelector('.message-list-inner')?.textContent).not.toContain('An archived question.');
    expect(within(dialog).getAllByRole('button')).toHaveLength(1);
    expect(dialog.querySelector('form, input, textarea, [contenteditable="true"]')).toBeNull();

    await fireEvent.click(within(dialog).getByRole('button', { name: 'Close archived transcript' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  });
});

describe('MessageList one mount per widget per run', () => {
  it('renders a non-interactive ready card while streaming and creates no session', async () => {
    app.activeRun = { ...run, status: 'streaming' };
    app.liveText = 'Partial answer.';
    app.liveWidgets = [widget];

    const { container } = render(MessageList);
    await waitFor(() => expect(container.querySelector('.widget-ready-card')).not.toBeNull());

    const card = container.querySelector('.widget-ready-card');
    expect(card?.textContent).toContain('Widget by Fixture weather');
    expect(card?.textContent).toContain('18 C and cloudy in Berlin.');
    expect(card?.textContent).toContain('Interactive widget will appear when the answer finishes.');
    expect(card?.querySelector('button, iframe, a')).toBeNull();
    expect(container.querySelector('.plugin-widget')).toBeNull();
    expect(container.querySelector('.plugin-widget-frame')).toBeNull();
    expect(vi.mocked(app.pluginWidgetSession)).not.toHaveBeenCalled();
    // The removed Live badge must not come back.
    expect(container.textContent).not.toContain('Live');
  });

  it('mounts the widget exactly once after completion', async () => {
    app.activeRun = { ...run, status: 'streaming' };
    app.liveText = 'Partial answer.';
    app.liveWidgets = [widget];

    const { container } = render(MessageList);
    await waitFor(() => expect(container.querySelector('.widget-ready-card')).not.toBeNull());
    expect(vi.mocked(app.pluginWidgetSession)).not.toHaveBeenCalled();

    // The store commits the assistant message and the run completes.
    app.conversationDetail = detail([storedAssistant]);
    app.activeRun = { ...run, status: 'completed', last_sequence: 4 };
    await tick();

    await waitFor(() => expect(container.querySelector('.plugin-widget-frame')).not.toBeNull());
    expect(container.querySelectorAll('.plugin-widget-frame')).toHaveLength(1);
    expect(container.querySelectorAll('.plugin-widget')).toHaveLength(1);
    expect(container.querySelector('.widget-ready-card')).toBeNull();
    expect(vi.mocked(app.pluginWidgetSession)).toHaveBeenCalledTimes(1);
  });

  it('renders the widget once from live parts for a cancelled run', async () => {
    app.activeRun = { ...run, status: 'cancelled', last_sequence: 2 };
    app.liveText = 'Partial answer.';
    app.liveWidgets = [widget];

    const { container } = render(MessageList);
    await waitFor(() => expect(container.querySelectorAll('.plugin-widget-frame')).toHaveLength(1));

    expect(container.querySelectorAll('.plugin-widget')).toHaveLength(1);
    expect(container.querySelector('.widget-ready-card')).toBeNull();
    expect(vi.mocked(app.pluginWidgetSession)).toHaveBeenCalledTimes(1);
  });

  it('does not duplicate the widget when a failed run committed a partial message', async () => {
    app.activeRun = { ...run, status: 'failed', last_sequence: 3 };
    app.liveText = 'Partial answer.';
    app.liveWidgets = [widget];
    app.conversationDetail = detail([storedAssistant]);

    const { container } = render(MessageList);
    await waitFor(() => expect(container.querySelector('.plugin-widget-frame')).not.toBeNull());
    await tick();

    // The stored message is the final container; the terminal partial article
    // filters the widget id it already owns.
    expect(container.querySelectorAll('.plugin-widget')).toHaveLength(1);
    expect(container.querySelectorAll('.plugin-widget-frame')).toHaveLength(1);
    expect(container.textContent).toContain('The weather is mild.');
    expect(vi.mocked(app.pluginWidgetSession)).toHaveBeenCalledTimes(1);
  });

  it('keeps the mounted widget and its local input across an unrelated conversation refresh', async () => {
    app.activeRun = { ...run, status: 'completed', last_sequence: 4 };
    app.conversationDetail = detail([storedAssistant]);

    const { container } = render(MessageList);
    await waitFor(() => expect(container.querySelector('.plugin-widget-frame')).not.toBeNull());

    const frame = container.querySelector('.plugin-widget-frame') as HTMLIFrameElement;
    frame.dataset.localInput = 'kept';

    // A refresh replaces the detail and the message object; the keyed message
    // and widget lists must reuse the same component and iframe.
    app.conversationDetail = detail([assistantMessage(storedContent, storedAssistant.id)]);
    await tick();
    await tick();

    const refreshed = container.querySelector('.plugin-widget-frame') as HTMLIFrameElement;
    expect(refreshed).toBe(frame);
    expect(refreshed.dataset.localInput).toBe('kept');
    expect(vi.mocked(app.pluginWidgetSession)).toHaveBeenCalledTimes(1);
  });
});
