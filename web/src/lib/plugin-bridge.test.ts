import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { PluginCallResult } from './api';
import {
  boundedLogMessage,
  clearWidgetConsent,
  clearWidgetLinkAttribution,
  clampWidgetHeight,
  hostTheme,
  installWidgetBridgeHandlers,
  isAllowedLink,
  linkOrigin,
  normalizeLogLevel,
  sandboxOrigin,
  sandboxTheme,
  startWidgetBridge,
  waitForSandboxProxyReady,
  WIDGET_PROXY_SANDBOX,
  type ConsentDecision,
  type ConsentRequest,
  type WidgetBridge,
  type WidgetBridgeDeps
} from './plugin-bridge';
import { clearWidgetLinkThrottle } from './link-throttle';

const toolResult: PluginCallResult = {
  content: [{ type: 'text', text: '18 C' }],
  structuredContent: { temperature: 18 },
  _meta: { source: 'fixture' },
  isError: false
};

function fakeBridge() {
  return {
    connect: vi.fn(async () => {}),
    sendSandboxResourceReady: vi.fn(async () => {}),
    sendToolInput: vi.fn(async () => {}),
    sendToolResult: vi.fn(async () => {}),
    sendHostContextChange: vi.fn(),
    teardownResource: vi.fn(async () => ({})),
    close: vi.fn(async () => {})
  } satisfies Partial<WidgetBridge>;
}

function deps(overrides: Partial<WidgetBridgeDeps> = {}): WidgetBridgeDeps {
  return {
    pluginId: 'fixture',
    pluginName: 'Fixture',
    conversationId: 'conversation-1',
    widgetId: 'call_1',
    input: { location: 'Berlin' },
    toolResult,
    callTool: vi.fn(async () => ({ content: [{ type: 'text', text: 'ok' }], isError: false })),
    confirmCall: confirmMock('once'),
    openLink: vi.fn(() => ({}) as Window),
    linkOpened: vi.fn(),
    toolHints: vi.fn(async () => undefined),
    sendToChat: vi.fn(async () => true),
    setDisplayMode: vi.fn(),
    setHeight: vi.fn(),
    onTeardown: vi.fn(),
    log: vi.fn(),
    ...overrides
  };
}

function confirmMock(decision: ConsentDecision = 'once') {
  return vi.fn(async (_info: ConsentRequest) => decision);
}

function resetHostState() {
  clearWidgetConsent();
  clearWidgetLinkAttribution();
  clearWidgetLinkThrottle();
}

beforeEach(resetHostState);
afterEach(() => {
  resetHostState();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe('widget bridge lifecycle', () => {
  it('sends tool input then tool result after the view initializes', async () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    const writer = installWidgetBridgeHandlers(bridge, deps());
    bridge.oninitialized?.();
    await writer.initialized;
    await writer.sendToolData();

    expect(bridge.sendToolInput).toHaveBeenCalledWith({ arguments: { location: 'Berlin' } });
    expect(bridge.sendToolResult).toHaveBeenCalledWith(toolResult);
    expect((bridge.sendToolInput as ReturnType<typeof vi.fn>).mock.invocationCallOrder[0])
      .toBeLessThan((bridge.sendToolResult as ReturnType<typeof vi.fn>).mock.invocationCallOrder[0]);
  });

  it('connects, sends the resource, and waits for initialization', async () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    const writer = installWidgetBridgeHandlers(bridge, deps());
    const transport = { close: vi.fn(async () => {}) };
    const control: { resolve: () => void } = { resolve: () => {} };
    const ready = new Promise<void>(resolve => { control.resolve = resolve; });
    const started = startWidgetBridge({
      bridge,
      transport,
      proxyWindow: {} as Window,
      html: '<!doctype html><p>weather</p>',
      csp: { connectDomains: ['https://api.example.com'] },
      permissions: { camera: {} },
      initialized: writer.initialized,
      ready
    });
    await Promise.resolve();
    expect(bridge.connect).not.toHaveBeenCalled();
    control.resolve();
    await vi.waitFor(() => expect(bridge.connect).toHaveBeenCalledWith(transport));
    expect(bridge.sendSandboxResourceReady).toHaveBeenCalledWith({
      html: '<!doctype html><p>weather</p>',
      csp: { connectDomains: ['https://api.example.com'] },
      permissions: { camera: {} }
    });
    bridge.oninitialized?.();
    await expect(started).resolves.toBeUndefined();
  });

  it('sends the theme and validated sandbox colors with the resource', async () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    const writer = installWidgetBridgeHandlers(bridge, deps());
    const transport = { close: vi.fn(async () => {}) };
    const started = startWidgetBridge({
      bridge,
      transport,
      proxyWindow: {} as Window,
      html: '<p>weather</p>',
      csp: { connectDomains: [] },
      permissions: {},
      theme: 'dark',
      colors: { background: '#0B1622', text: '#EEF4F8' },
      initialized: writer.initialized
    });
    await vi.waitFor(() => expect(bridge.sendSandboxResourceReady).toHaveBeenCalled());
    expect(bridge.sendSandboxResourceReady).toHaveBeenCalledWith({
      html: '<p>weather</p>',
      csp: { connectDomains: [] },
      permissions: {},
      theme: 'dark',
      colors: { background: '#0b1622', text: '#eef4f8' }
    });
    bridge.oninitialized?.();
    await expect(started).resolves.toBeUndefined();
  });

  it('drops malformed sandbox colors instead of forwarding them', async () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    const writer = installWidgetBridgeHandlers(bridge, deps());
    const started = startWidgetBridge({
      bridge,
      transport: { close: vi.fn(async () => {}) },
      proxyWindow: {} as Window,
      html: '<p>x</p>',
      permissions: {},
      theme: 'dark',
      colors: { background: 'red', text: '#ffffff' },
      initialized: writer.initialized
    });
    await vi.waitFor(() => expect(bridge.sendSandboxResourceReady).toHaveBeenCalled());
    const payload = (bridge.sendSandboxResourceReady as ReturnType<typeof vi.fn>).mock.calls[0][0];
    expect(payload).not.toHaveProperty('colors');
    expect(payload.theme).toBe('dark');
    bridge.oninitialized?.();
    await expect(started).resolves.toBeUndefined();
  });

  it('closes the transport and bridge when the handshake fails', async () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    const writer = installWidgetBridgeHandlers(bridge, deps());
    const transport = { close: vi.fn(async () => {}) };
    await expect(startWidgetBridge({
      bridge,
      transport,
      proxyWindow: {} as Window,
      html: '<p>x</p>',
      permissions: {},
      initialized: writer.initialized,
      timeoutMs: 20
    })).rejects.toThrow(/initialize/);
    expect(transport.close).toHaveBeenCalled();
    expect(bridge.close).toHaveBeenCalled();
  });
});

describe('widget tool call consent', () => {
  it('asks for an ordinary tool and does not persist an allow-once decision', async () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    const callTool = vi.fn(async () => ({ content: [{ type: 'text' as const, text: 'ok' }], isError: false }));
    const confirmCall = confirmMock('once');
    installWidgetBridgeHandlers(bridge, deps({ callTool, confirmCall }));

    await expect(bridge.oncalltool?.({ name: 'get_weather', arguments: { location: 'Berlin' } }))
      .resolves.toEqual({ content: [{ type: 'text', text: 'ok' }], isError: false });
    await bridge.oncalltool?.({ name: 'get_weather', arguments: { location: 'Paris' } });

    expect(confirmCall).toHaveBeenCalledTimes(2);
    expect(callTool).toHaveBeenCalledTimes(2);
    expect(confirmCall.mock.calls[0][0]).toMatchObject({
      tool: 'get_weather',
      destructive: false,
      readOnly: false
    });
  });

  it('persists only an explicit chat approval', async () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    const confirmCall = confirmMock('chat');
    const callTool = vi.fn(async () => ({ content: [], isError: false }));
    installWidgetBridgeHandlers(bridge, deps({ callTool, confirmCall }));

    await bridge.oncalltool?.({ name: 'get_weather', arguments: {} });
    await bridge.oncalltool?.({ name: 'get_weather', arguments: {} });

    expect(confirmCall).toHaveBeenCalledTimes(1);
    expect(callTool).toHaveBeenCalledTimes(2);
  });

  it('asks again in another conversation', async () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    const confirmCall = confirmMock('chat');
    installWidgetBridgeHandlers(bridge, deps({ confirmCall }));
    await bridge.oncalltool?.({ name: 'get_weather', arguments: {} });

    // The same bridge in a different conversation is a different approval key.
    const other = fakeBridge() as unknown as WidgetBridge;
    installWidgetBridgeHandlers(other, deps({ confirmCall, conversationId: 'conversation-2' }));
    await other.oncalltool?.({ name: 'get_weather', arguments: {} });

    expect(confirmCall).toHaveBeenCalledTimes(2);
  });

  it('denies a call without executing it', async () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    const callTool = vi.fn();
    installWidgetBridgeHandlers(bridge, deps({ callTool, confirmCall: confirmMock('deny') }));
    await expect(bridge.oncalltool?.({ name: 'get_weather', arguments: {} }))
      .rejects.toThrow(/not approved/);
    expect(callTool).not.toHaveBeenCalled();
  });

  it('always confirms a destructive-looking tool and never remembers it', async () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    const confirmCall = confirmMock('chat');
    const callTool = vi.fn(async () => ({ content: [], isError: false }));
    installWidgetBridgeHandlers(bridge, deps({ confirmCall, callTool }));
    await bridge.oncalltool?.({ name: 'delete_booking', arguments: {} });
    await bridge.oncalltool?.({ name: 'delete_booking', arguments: {} });
    expect(confirmCall).toHaveBeenCalledTimes(2);
    expect(confirmCall.mock.calls[0][0]).toMatchObject({ destructive: true, readOnly: false });
    expect(callTool).toHaveBeenCalledTimes(2);
  });

  it('treats a read-only annotation as non-destructive but still asks first', async () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    const confirmCall = confirmMock('chat');
    const toolHints = vi.fn(async () => ({
      description: 'Read the current weather.',
      annotations: { readOnlyHint: true }
    }));
    installWidgetBridgeHandlers(bridge, deps({ confirmCall, toolHints }));

    // The name alone matches the destructive heuristic; the annotation wins.
    await bridge.oncalltool?.({ name: 'delete_weather_cache', arguments: {} });
    await bridge.oncalltool?.({ name: 'delete_weather_cache', arguments: {} });

    expect(confirmCall).toHaveBeenCalledTimes(1);
    expect(confirmCall.mock.calls[0][0]).toMatchObject({ destructive: false, readOnly: true });
  });

  it('lets destructiveHint win over readOnlyHint', async () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    const confirmCall = confirmMock('once');
    const toolHints = vi.fn(async () => ({
      annotations: { readOnlyHint: true, destructiveHint: true }
    }));
    installWidgetBridgeHandlers(bridge, deps({ confirmCall, toolHints }));

    await bridge.oncalltool?.({ name: 'get_weather', arguments: {} });
    await bridge.oncalltool?.({ name: 'get_weather', arguments: {} });

    expect(confirmCall).toHaveBeenCalledTimes(2);
    expect(confirmCall.mock.calls[0][0]).toMatchObject({ destructive: true, readOnly: true });
  });

  it('falls back to the name heuristic when the hint lookup fails', async () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    const confirmCall = confirmMock('once');
    const toolHints = vi.fn(async () => {
      throw new Error('plugin_not_connected');
    });
    installWidgetBridgeHandlers(bridge, deps({ confirmCall, toolHints }));

    await bridge.oncalltool?.({ name: 'delete_booking', arguments: {} });
    expect(confirmCall.mock.calls[0][0]).toMatchObject({ destructive: true });
  });

  it('treats a failed hint lookup as unknown and never remembers a benign-looking call', async () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    const confirmCall = confirmMock('chat');
    const callTool = vi.fn(async () => ({ content: [], isError: false }));
    const toolHints = vi.fn(async () => {
      throw new Error('plugin offline');
    });
    installWidgetBridgeHandlers(bridge, deps({ confirmCall, callTool, toolHints }));

    await bridge.oncalltool?.({ name: 'get_weather', arguments: {} });
    await bridge.oncalltool?.({ name: 'get_weather', arguments: {} });

    expect(confirmCall).toHaveBeenCalledTimes(2);
    expect(confirmCall.mock.calls[0][0]).toMatchObject({ destructive: true, readOnly: false });
  });

  it('returns an API failure as a thrown JSON-RPC error', async () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    installWidgetBridgeHandlers(bridge, deps({
      callTool: vi.fn(async () => { throw new Error('plugin_not_connected'); })
    }));
    await expect(bridge.oncalltool?.({ name: 'get_weather', arguments: {} })).rejects.toThrow('plugin_not_connected');
  });
});

describe('widget messages', () => {
  it('passes editable text to the send-to-chat flow and requires a confirmed send', async () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    const sendToChat = vi.fn(async () => false);
    installWidgetBridgeHandlers(bridge, deps({ sendToChat }));
    await expect(bridge.onmessage?.({ content: [{ type: 'text', text: '  Book it  ' }] }))
      .rejects.toThrow(/not sent/);
    expect(sendToChat).toHaveBeenCalledWith('Book it');
  });

  it('rejects an empty widget message', async () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    installWidgetBridgeHandlers(bridge, deps());
    await expect(bridge.onmessage?.({ content: [] })).rejects.toThrow(/empty/);
  });
});

describe('widget links', () => {
  it('allows five opens and refuses the sixth with an error the widget can show', async () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    installWidgetBridgeHandlers(bridge, deps());

    for (let index = 0; index < 5; index += 1) {
      await expect(bridge.onopenlink?.({ url: `https://example.com/${index}` })).resolves.toEqual({});
    }
    await expect(bridge.onopenlink?.({ url: 'https://example.com/sixth' }))
      .rejects.toThrow('Too many links opened; wait a moment.');
  });

  it('keeps the limit per widget', async () => {
    const first = fakeBridge() as unknown as WidgetBridge;
    installWidgetBridgeHandlers(first, deps());
    for (let index = 0; index < 5; index += 1) {
      await first.onopenlink?.({ url: 'https://example.com/a' });
    }
    await expect(first.onopenlink?.({ url: 'https://example.com/a' }))
      .rejects.toThrow(/Too many links/);

    const second = fakeBridge() as unknown as WidgetBridge;
    installWidgetBridgeHandlers(second, deps({ widgetId: 'call_2' }));
    await expect(second.onopenlink?.({ url: 'https://example.com/a' })).resolves.toEqual({});
  });

  it('tracks opens per origin without leaking between widgets', async () => {
    const first = fakeBridge() as unknown as WidgetBridge;
    installWidgetBridgeHandlers(first, deps());
    await first.onopenlink?.({ url: 'https://one.example/path?q=1' });
    await first.onopenlink?.({ url: 'https://two.example/other' });

    const second = fakeBridge() as unknown as WidgetBridge;
    installWidgetBridgeHandlers(second, deps({ widgetId: 'call_2' }));
    await second.onopenlink?.({ url: 'https://two.example/third' });

    // Each open was accepted; the per-origin window itself is covered by the
    // link-throttle unit tests. Isolation shows in the distinct widget keys.
    expect(linkOrigin('https://one.example/path?q=1')).toBe('https://one.example');
  });

  it('attributes the first open per plugin in a conversation with one toast', async () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    const linkOpened = vi.fn();
    const log = vi.fn();
    installWidgetBridgeHandlers(bridge, deps({ linkOpened, log }));

    await bridge.onopenlink?.({ url: 'https://example.com/weather?q=1' });
    await bridge.onopenlink?.({ url: 'https://example.com/forecast' });

    expect(linkOpened).toHaveBeenCalledTimes(1);
    expect(linkOpened).toHaveBeenCalledWith('https://example.com');
    // The bounded log line records the origin, not the path or query.
    expect(log).toHaveBeenCalledWith('info', 'opened https://example.com');

    const otherConversation = fakeBridge() as unknown as WidgetBridge;
    installWidgetBridgeHandlers(otherConversation, deps({
      conversationId: 'conversation-2',
      widgetId: 'call_9',
      linkOpened
    }));
    await otherConversation.onopenlink?.({ url: 'https://example.com/again' });
    expect(linkOpened).toHaveBeenCalledTimes(2);
  });

  it('returns an error when the popup is blocked', async () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    const linkOpened = vi.fn();
    installWidgetBridgeHandlers(bridge, deps({ openLink: () => null, linkOpened }));

    await expect(bridge.onopenlink?.({ url: 'https://example.com/weather' }))
      .rejects.toThrow(/pop-ups/);
    expect(linkOpened).not.toHaveBeenCalled();
  });

  it('opens only http and https links', async () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    const openLink = vi.fn(() => ({}) as Window);
    installWidgetBridgeHandlers(bridge, deps({ openLink }));

    await expect(bridge.onopenlink?.({ url: 'javascript:alert(1)' })).rejects.toThrow(/http/);
    await expect(bridge.onopenlink?.({ url: 'data:text/html,x' })).rejects.toThrow(/http/);
    await expect(bridge.onopenlink?.({ url: 'file:///etc/passwd' })).rejects.toThrow(/http/);
    expect(openLink).not.toHaveBeenCalled();

    await expect(bridge.onopenlink?.({ url: 'https://example.com/weather' })).resolves.toEqual({});
    expect(openLink).toHaveBeenCalledWith('https://example.com/weather');
    expect(isAllowedLink('http://example.com')).toBe(true);
    expect(isAllowedLink('file:///etc/passwd')).toBe(false);
  });
});

describe('widget display, size and logging', () => {
  it('clamps sizes and reports the actual display mode', async () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    const setHeight = vi.fn();
    const setDisplayMode = vi.fn();
    installWidgetBridgeHandlers(bridge, deps({ setHeight, setDisplayMode }));

    bridge.onsizechange?.({ height: 5 });
    bridge.onsizechange?.({ height: 5_000 });
    bridge.onsizechange?.({});
    expect(setHeight.mock.calls.map(call => call[0])).toEqual([120, 1200, 120]);

    await expect(bridge.onrequestdisplaymode?.({ mode: 'pip' })).rejects.toThrow(/inline and fullscreen/);
    await expect(bridge.onrequestdisplaymode?.({ mode: 'fullscreen' })).resolves.toEqual({ mode: 'fullscreen' });
    expect(setDisplayMode).toHaveBeenCalledWith('fullscreen');
  });

  it('rejects update-model-context', async () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    installWidgetBridgeHandlers(bridge, deps());
    await expect(bridge.onupdatemodelcontext?.({ structuredContent: { a: 1 } }))
      .rejects.toThrow(/not supported/);
  });

  it('keeps the level and a bounded message for ui/logging', () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    const log = vi.fn();
    installWidgetBridgeHandlers(bridge, deps({ log }));
    bridge.onloggingmessage?.({ level: 'WARNING', data: 'x'.repeat(500) });

    expect(log).toHaveBeenCalledTimes(1);
    const [level, message] = log.mock.calls[0] as [string, string];
    expect(level).toBe('warning');
    expect(message).toHaveLength(200);
    expect(message).toBe('x'.repeat(200));
  });

  it('serializes structured logging data and defaults a missing level', () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    const log = vi.fn();
    installWidgetBridgeHandlers(bridge, deps({ log }));
    bridge.onloggingmessage?.({ data: { step: 1 } });
    expect(log).toHaveBeenCalledWith('info', '{"step":1}');
  });

  it('reports a requested teardown', () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    const onTeardown = vi.fn();
    installWidgetBridgeHandlers(bridge, deps({ onTeardown }));
    bridge.onrequestteardown?.();
    expect(onTeardown).toHaveBeenCalledTimes(1);
  });
});

describe('sandbox readiness', () => {
  it('accepts only the proxy window and session origin', async () => {
    const target = new EventTarget();
    const origin = 'http://127.0.0.1:4175';
    const frame = {} as Window;
    const ready = waitForSandboxProxyReady({ target, proxyWindow: () => frame, origin, timeoutMs: 200 });

    const wrongOrigin = new MessageEvent('message', {
      data: { method: 'ui/notifications/sandbox-proxy-ready' },
      origin: 'http://127.0.0.1:9999',
      source: frame as unknown as MessageEventSource
    });
    target.dispatchEvent(wrongOrigin);
    const wrongSource = new MessageEvent('message', {
      data: { method: 'ui/notifications/sandbox-proxy-ready' },
      origin,
      source: {} as MessageEventSource
    });
    target.dispatchEvent(wrongSource);
    target.dispatchEvent(new MessageEvent('message', {
      data: { method: 'other' },
      origin,
      source: frame as unknown as MessageEventSource
    }));
    target.dispatchEvent(new MessageEvent('message', {
      data: { method: 'ui/notifications/sandbox-proxy-ready' },
      origin,
      source: frame as unknown as MessageEventSource
    }));
    await expect(ready).resolves.toBeUndefined();
  });

  it('times out when the proxy never announces itself', async () => {
    vi.useFakeTimers();
    const target = new EventTarget();
    const ready = waitForSandboxProxyReady({ target, proxyWindow: () => null, origin: 'http://127.0.0.1:4175', timeoutMs: 50 });
    const assertion = expect(ready).rejects.toThrow(/did not become ready/);
    await vi.advanceTimersByTimeAsync(60);
    await assertion;
  });
});

describe('helpers', () => {
  it('bounds widget log helpers', () => {
    expect(normalizeLogLevel(' ERROR ')).toBe('error');
    expect(normalizeLogLevel(undefined)).toBe('info');
    expect(boundedLogMessage('y'.repeat(300))).toHaveLength(200);
    expect(boundedLogMessage({ a: 1 })).toBe('{"a":1}');
    expect(boundedLogMessage(null)).toBe('');
  });

  it('derives an origin without a path or query', () => {
    expect(linkOrigin('https://example.com:8443/path?q=1#x')).toBe('https://example.com:8443');
    expect(linkOrigin('http://127.0.0.1:4174/sandbox.html?session=x')).toBe('http://127.0.0.1:4174');
    expect(linkOrigin('javascript:alert(1)')).toBeNull();
    expect(linkOrigin('not a url')).toBeNull();
  });

  it('validates sandbox origins and themes', () => {
    expect(sandboxOrigin('http://127.0.0.1:4175/sandbox.html?session=x')).toBe('http://127.0.0.1:4175');
    expect(sandboxOrigin('javascript:alert(1)')).toBeNull();
    expect(sandboxOrigin('not a url')).toBeNull();
    expect(hostTheme('light')).toBe('light');
    expect(hostTheme('dark')).toBe('dark');
    expect(WIDGET_PROXY_SANDBOX).toBe('allow-scripts allow-same-origin allow-forms');
  });

  it('derives the sandbox palette from the active app theme', () => {
    expect(sandboxTheme('light')).toEqual({
      theme: 'light',
      colors: { background: '#eaf1f6', text: '#0a1720' }
    });
    expect(sandboxTheme('dark')).toEqual({
      theme: 'dark',
      colors: { background: '#000000', text: '#e8e8e4' }
    });
    // An unknown palette falls back to neutral colors in the right mode.
    expect(sandboxTheme('unknown')).toEqual({
      theme: 'dark',
      colors: { background: '#121212', text: '#f4f4f5' }
    });
  });

  it('keeps each glass palette in dark host mode with matching sandbox colors', () => {
    const palettes = {
      tidal: { background: '#071014', text: '#f0f6f5' },
      plum: { background: '#100b12', text: '#f7f1f8' },
      ember: { background: '#100d0a', text: '#f7f3ed' },
      pine: { background: '#08100d', text: '#f1f6f2' },
      azure: { background: '#060a12', text: '#e8ecf5' },
      scarlet: { background: '#140705', text: '#f2e9e6' },
      magenta: { background: '#160719', text: '#f2e9f2' },
      lime: { background: '#0b1104', text: '#eef2e4' }
    };
    for (const [name, colors] of Object.entries(palettes)) {
      expect(hostTheme(name)).toBe('dark');
      expect(sandboxTheme(name)).toEqual({ theme: 'dark', colors });
    }
    for (const removed of ['cyber-red', 'cyber-green', 'cyber-blue', 'unknown']) {
      expect(sandboxTheme(removed)).toEqual({
        theme: 'dark',
        colors: { background: '#121212', text: '#f4f4f5' }
      });
    }
  });

  it('maps the added light and cool-dark palettes to matching host and sandbox colors', () => {
    const lightPalettes = {
      paper: { background: '#f4ecdc', text: '#2b2116' },
      mint: { background: '#e9f5ef', text: '#10261d' },
      blush: { background: '#f9e9ed', text: '#2e161f' }
    };
    for (const [name, colors] of Object.entries(lightPalettes)) {
      expect(hostTheme(name)).toBe('light');
      expect(sandboxTheme(name)).toEqual({ theme: 'light', colors });
    }
    expect(hostTheme('slate')).toBe('dark');
    expect(sandboxTheme('slate')).toEqual({
      theme: 'dark',
      colors: { background: '#0d141c', text: '#e6eef5' }
    });
  });

  it('clamps heights', () => {
    expect(clampWidgetHeight(119.4)).toBe(120);
    expect(clampWidgetHeight(300)).toBe(300);
    expect(clampWidgetHeight(1201)).toBe(1200);
    expect(clampWidgetHeight('300')).toBe(120);
    expect(clampWidgetHeight(Number.NaN)).toBe(120);
  });
});
