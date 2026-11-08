import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { PluginCallResult } from './api';
import {
  clearWidgetConsent,
  clampWidgetHeight,
  hostTheme,
  installWidgetBridgeHandlers,
  isAllowedLink,
  sandboxOrigin,
  startWidgetBridge,
  waitForSandboxProxyReady,
  WIDGET_PROXY_SANDBOX,
  type WidgetBridge,
  type WidgetBridgeDeps
} from './plugin-bridge';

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
    input: { location: 'Berlin' },
    toolResult,
    callTool: vi.fn(async () => ({ content: [{ type: 'text', text: 'ok' }], isError: false })),
    confirmCall: vi.fn(async () => true),
    openLink: vi.fn(),
    sendToChat: vi.fn(async () => true),
    setDisplayMode: vi.fn(),
    setHeight: vi.fn(),
    onTeardown: vi.fn(),
    log: vi.fn(),
    ...overrides
  };
}

beforeEach(() => clearWidgetConsent());
afterEach(() => {
  clearWidgetConsent();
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
  it('asks once for an ordinary tool and remembers the approval', async () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    const callTool = vi.fn(async () => ({ content: [{ type: 'text' as const, text: 'ok' }], isError: false }));
    const confirmCall = vi.fn(async () => true);
    installWidgetBridgeHandlers(bridge, deps({ callTool, confirmCall }));

    await expect(bridge.oncalltool?.({ name: 'get_weather', arguments: { location: 'Berlin' } }))
      .resolves.toEqual({ content: [{ type: 'text', text: 'ok' }], isError: false });
    await bridge.oncalltool?.({ name: 'get_weather', arguments: { location: 'Paris' } });

    expect(confirmCall).toHaveBeenCalledTimes(1);
    expect(callTool).toHaveBeenCalledTimes(2);
  });

  it('denies a call without executing it', async () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    const callTool = vi.fn();
    installWidgetBridgeHandlers(bridge, deps({ callTool, confirmCall: vi.fn(async () => false) }));
    await expect(bridge.oncalltool?.({ name: 'get_weather', arguments: {} }))
      .rejects.toThrow(/not approved/);
    expect(callTool).not.toHaveBeenCalled();
  });

  it('always confirms a destructive-looking tool', async () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    const confirmCall = vi.fn(async () => true);
    installWidgetBridgeHandlers(bridge, deps({ confirmCall }));
    await bridge.oncalltool?.({ name: 'delete_booking', arguments: {} });
    await bridge.oncalltool?.({ name: 'delete_booking', arguments: {} });
    expect(confirmCall).toHaveBeenCalledTimes(2);
  });

  it('returns an API failure as a thrown JSON-RPC error', async () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    installWidgetBridgeHandlers(bridge, deps({
      callTool: vi.fn(async () => { throw new Error('plugin_not_connected'); })
    }));
    await expect(bridge.oncalltool?.({ name: 'get_weather', arguments: {} })).rejects.toThrow('plugin_not_connected');
  });
});

describe('widget messages and links', () => {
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

  it('opens only http and https links', async () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    const openLink = vi.fn();
    installWidgetBridgeHandlers(bridge, deps({ openLink }));

    await expect(bridge.onopenlink?.({ url: 'javascript:alert(1)' })).rejects.toThrow(/http/);
    await expect(bridge.onopenlink?.({ url: 'data:text/html,x' })).rejects.toThrow(/http/);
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

  it('logs only the plugin id and level', () => {
    const bridge = fakeBridge() as unknown as WidgetBridge;
    const log = vi.fn();
    installWidgetBridgeHandlers(bridge, deps({ log }));
    bridge.onloggingmessage?.({ level: 'warning' });
    expect(log).toHaveBeenCalledWith('fixture: warning');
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
  it('validates sandbox origins and themes', () => {
    expect(sandboxOrigin('http://127.0.0.1:4175/sandbox.html?session=x')).toBe('http://127.0.0.1:4175');
    expect(sandboxOrigin('javascript:alert(1)')).toBeNull();
    expect(sandboxOrigin('not a url')).toBeNull();
    expect(hostTheme('light')).toBe('light');
    expect(hostTheme('cyber-blue')).toBe('dark');
    expect(WIDGET_PROXY_SANDBOX).toBe('allow-scripts allow-same-origin allow-forms');
  });

  it('clamps heights', () => {
    expect(clampWidgetHeight(119.4)).toBe(120);
    expect(clampWidgetHeight(300)).toBe(300);
    expect(clampWidgetHeight(1201)).toBe(1200);
    expect(clampWidgetHeight('300')).toBe(120);
    expect(clampWidgetHeight(Number.NaN)).toBe(120);
  });
});
