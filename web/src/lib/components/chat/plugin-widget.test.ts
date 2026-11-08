import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, waitFor } from '@testing-library/svelte';
import PluginWidget from './PluginWidget.svelte';
import MessageItem from './MessageItem.svelte';
import { app } from '../../app-state.svelte';
import type { Message, PluginSummary, WidgetPart } from '../../api';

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
  meta: { source: 'weather-api' },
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

beforeEach(() => {
  app.plugins = [];
  app.selectedConversationId = 'c1';
});

afterEach(() => {
  cleanup();
  app.plugins = [];
  vi.restoreAllMocks();
});

describe('PluginWidget fallbacks', () => {
  it('renders a readable fallback when the plugin is not configured', async () => {
    const { container } = render(PluginWidget, { props: { widget } });
    await waitFor(() => expect(container.textContent).toContain('Widget unavailable'));
    expect(container.textContent).toContain('not configured');
    expect(container.textContent).toContain('18 C and cloudy in Berlin.');
    expect(container.textContent).toContain('temperature');
    expect(container.textContent).toContain('Widget by fixture');
    expect(container.querySelector('iframe')).toBeNull();
  });

  it('renders a readable fallback when the plugin is disabled', async () => {
    app.plugins = [{ ...plugin, enabled: false, connected: false }];
    const { container } = render(PluginWidget, { props: { widget } });
    await waitFor(() => expect(container.textContent).toContain('Widget unavailable'));
    expect(container.textContent).toContain('turned off');
    expect(container.querySelector('iframe')).toBeNull();
  });

  it('does not put plugin HTML into the app DOM when the session fails', async () => {
    app.plugins = [plugin];
    vi.spyOn(app, 'pluginWidgetSession').mockRejectedValue(new Error('plugin_not_connected'));
    const { container } = render(PluginWidget, { props: { widget } });
    await waitFor(() => expect(container.textContent).toContain('plugin_not_connected'));
    expect(container.textContent).toContain('Retry widget');
    expect(container.querySelector('iframe')).toBeNull();
    expect(container.innerHTML).not.toContain('<script');
  });
});

describe('MessageItem plugin widgets', () => {
  it('renders one PluginWidget per stored widget part after the text', () => {
    const message: Message = {
      id: 'm1',
      conversation_id: 'c1',
      branch_id: 'b1',
      parent_id: null,
      role: 'assistant',
      content_json: JSON.stringify([
        { type: 'text', text: 'The weather is mild.' },
        widget
      ]),
      created_at_ms: 1
    };
    const { container } = render(MessageItem, { props: { message } });
    const widgets = container.querySelectorAll('.plugin-widget');
    expect(widgets).toHaveLength(1);
    expect(container.textContent).toContain('The weather is mild.');
    expect(container.textContent).toContain('Widget by fixture');
  });

  it('shows at most four stored widget parts', () => {
    const message: Message = {
      id: 'm2',
      conversation_id: 'c1',
      branch_id: 'b1',
      parent_id: null,
      role: 'assistant',
      content_json: JSON.stringify([
        { type: 'text', text: 'Widgets follow.' },
        ...Array.from({ length: 6 }, (_, index) => ({ ...widget, widget_id: `call_${index}` }))
      ]),
      created_at_ms: 1
    };
    const { container } = render(MessageItem, { props: { message } });
    expect(container.querySelectorAll('.plugin-widget')).toHaveLength(4);
  });
});
