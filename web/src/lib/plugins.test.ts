import { beforeEach, describe, expect, it } from 'vitest';
import type { PluginTool, WidgetPart } from './api';
import {
  boundedJsonPreview,
  derivePluginId,
  fallbackTable,
  isDestructiveTool,
  liveWidgetPart,
  MAX_MESSAGE_WIDGETS,
  parseWidgetParts,
  permissionsToObject,
  pluginDomains,
  pluginDomainsSummary,
  pluginLabel,
  validPluginId
} from './plugins';

function widget(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    type: 'widget',
    widget_id: 'call_abc',
    plugin_id: 'fixture',
    resource_uri: 'ui://fixture/weather',
    tool_call_id: 'call_abc',
    tool_name: 'get_weather',
    input: { location: 'Berlin' },
    content_text: '18 C and cloudy in Berlin.',
    structured_content: { temperature: 18, conditions: 'cloudy' },
    meta: { source: 'weather-api' },
    ui_meta: { prefers_border: true },
    ...overrides
  };
}

function messageContent(parts: unknown[]): string {
  return JSON.stringify([{ type: 'text', text: 'Here is the weather.' }, ...parts]);
}

describe('plugin widget parts', () => {
  it('parses bounded widget parts and ignores other parts', () => {
    const parts = parseWidgetParts(messageContent([widget(), { type: 'attachment', attachment_id: 'a1' }]));
    expect(parts).toHaveLength(1);
    expect(parts[0]).toMatchObject<Partial<WidgetPart>>({
      widget_id: 'call_abc',
      plugin_id: 'fixture',
      tool_name: 'get_weather',
      content_text: '18 C and cloudy in Berlin.'
    });
    expect(parts[0].input).toEqual({ location: 'Berlin' });
  });

  it('drops malformed parts without failing the message', () => {
    const parts = parseWidgetParts(messageContent([
      widget({ plugin_id: 'Not Valid' }),
      widget({ widget_id: '' }),
      widget({ resource_uri: 'https://example.com' }),
      widget({ tool_name: '' }),
      'not-an-object',
      widget({ widget_id: 'call_ok' })
    ]));
    expect(parts.map(part => part.widget_id)).toEqual(['call_ok']);
  });

  it('caps widgets per message', () => {
    const parts = parseWidgetParts(messageContent(
      Array.from({ length: 9 }, (_, index) => widget({ widget_id: `call_${index}` }))
    ));
    expect(parts).toHaveLength(MAX_MESSAGE_WIDGETS);
    expect(parts.map(part => part.widget_id)).toEqual(['call_0', 'call_1', 'call_2', 'call_3']);
  });

  it('returns an empty list for invalid JSON', () => {
    expect(parseWidgetParts('{not json')).toEqual([]);
    expect(parseWidgetParts('{"type":"widget"}')).toEqual([]);
  });

  it('builds a live widget from a widget_ready event', () => {
    const part = liveWidgetPart(widget({ type: 'widget_ready' }));
    expect(part?.widget_id).toBe('call_abc');
    expect(part?.ui_meta.prefers_border).toBe(true);
  });
});

describe('plugin safety helpers', () => {
  it('treats consequential tool names as destructive', () => {
    expect(isDestructiveTool('delete_room')).toBe(true);
    expect(isDestructiveTool('get_weather')).toBe(false);
    expect(isDestructiveTool('weather', 'Writes a booking')).toBe(true);
  });

  it('redacts secret-looking keys and truncates previews', () => {
    const preview = boundedJsonPreview({ location: 'Berlin', api_token: 'secret-value', nested: { password: 'hunter2' } });
    expect(preview).toContain('"location": "Berlin"');
    expect(preview).toContain('[redacted]');
    expect(preview).not.toContain('secret-value');
    expect(preview).not.toContain('hunter2');
    expect(boundedJsonPreview({ blob: 'x'.repeat(4_000) }, 100)).toContain('truncated');
  });

  it('derives a valid plugin id from a name', () => {
    expect(derivePluginId('Local Weather!')).toBe('local-weather');
    expect(derivePluginId('   ')).toBe('plugin');
    expect(validPluginId('local-weather_2')).toBe(true);
    expect(validPluginId('Local')).toBe(false);
    expect(validPluginId('')).toBe(false);
  });

  it('maps permissions and summarizes declared domains', () => {
    expect(permissionsToObject(['camera', 'clipboardWrite', 'unknown'])).toEqual({
      camera: {},
      clipboardWrite: {}
    });
    const tools: PluginTool[] = [
      { name: 'a', namespaced_name: 'plugin__fixture__a', description: '', input_schema: {}, visibility: ['model'], ui: { resource_id: 'r', resource_uri: 'ui://x', csp: { connect_domains: ['https://api.example.com'], resourceDomains: ['https://cdn.example.com'] } } },
      { name: 'b', namespaced_name: 'plugin__fixture__b', description: '', input_schema: {}, visibility: ['app'], ui: { resource_id: 'r', resource_uri: 'ui://x', csp: { connectDomains: ['https://api.example.com'], frameDomains: ['https://player.example.com'] } } }
    ];
    expect(pluginDomains(tools)).toEqual([
      'https://api.example.com',
      'https://cdn.example.com',
      'https://player.example.com'
    ]);
    expect(pluginDomainsSummary([])).toBe('No declared network domains');
  });

  it('builds a readable fallback table from arrays or rows objects', () => {
    expect(fallbackTable([{ region: 'North', revenue: 72000 }])).toEqual({
      columns: ['region', 'revenue'],
      rows: [['North', '72000']]
    });
    expect(fallbackTable({ rows: [{ a: true }] })).toEqual({ columns: ['a'], rows: [['true']] });
    expect(fallbackTable('nope')).toBeNull();
  });

  it('labels a widget with the plugin name or id', () => {
    expect(pluginLabel({ id: 'fixture', name: 'Fixture', url: '', enabled: true, connected: true, tool_count: 1, last_error_class: null }, 'fixture')).toBe('Fixture');
    expect(pluginLabel(undefined, 'fixture')).toBe('fixture');
  });
});
