import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, waitFor } from '@testing-library/svelte';
import { tick } from 'svelte';
import PluginWidget from './PluginWidget.svelte';
import PluginWidgetFallback from './PluginWidgetFallback.svelte';
import MessageItem from './MessageItem.svelte';
import { app } from '../../app-state.svelte';
import { confirmDialog } from '../../confirm.svelte';
import { toasts } from '../../toasts.svelte';
import { DEFAULT_WIDGET_HEIGHT, MIN_WIDGET_HEIGHT, validPluginDomain } from '../../plugins';
import { clearWidgetConsent, clearWidgetLinkAttribution, type WidgetBridgeDeps } from '../../plugin-bridge';
import { clearWidgetLinkThrottle } from '../../link-throttle';
import { clearWidgetHtmlCache } from '../../widget-html-cache';
import {
  ApiRequestError,
  type Message,
  type PluginSummary,
  type PluginTool,
  type PluginUiSession,
  type WidgetPart
} from '../../api';

const closeGate = vi.hoisted(() => ({ promise: null as Promise<void> | null }));

vi.mock('@modelcontextprotocol/ext-apps/app-bridge', () => {
  class FakeAppBridge {
    connect = vi.fn(async () => {});
    close = vi.fn(async () => {
      if (closeGate.promise) await closeGate.promise;
    });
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

const bridgeCapture = vi.hoisted(() => ({
  deps: null as WidgetBridgeDeps | null
}));

vi.mock('../../plugin-bridge', async importOriginal => {
  const actual = await importOriginal<typeof import('../../plugin-bridge')>();
  return {
    ...actual,
    waitForSandboxProxyReady: vi.fn(async () => {}),
    installWidgetBridgeHandlers: vi.fn((_bridge: unknown, deps: WidgetBridgeDeps) => {
      bridgeCapture.deps = deps;
      return {
        initialized: Promise.resolve(),
        sendToolData: vi.fn(async () => {})
      };
    }),
    startWidgetBridge: vi.fn(async () => {})
  };
});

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

const session: PluginUiSession = {
  token: 'session-token',
  proxy_url: 'http://127.0.0.1:4174/sandbox.html?session=test',
  csp: {},
  permissions: [],
  resource_uri: 'ui://fixture/weather',
  resource_id: 'fixture/weather',
  expires_at_ms: 1
};

const pluginTools: PluginTool[] = [
  {
    name: 'get_weather',
    namespaced_name: 'plugin__fixture__get_weather',
    description: 'Current weather for a place.',
    input_schema: {},
    visibility: ['model'],
    ui: {
      resource_id: 'resource-1',
      resource_uri: 'ui://fixture/weather',
      csp: { connect_domains: ['https://api.example.com'] }
    },
    annotations: { readOnlyHint: true, idempotentHint: true }
  }
];

const shells: HTMLElement[] = [];

class FakeIntersectionObserver {
  static instances: FakeIntersectionObserver[] = [];

  callback: IntersectionObserverCallback;
  elements = new Set<Element>();

  constructor(callback: IntersectionObserverCallback) {
    this.callback = callback;
    FakeIntersectionObserver.instances.push(this);
  }

  observe(target: Element) {
    this.elements.add(target);
  }

  unobserve(target: Element) {
    this.elements.delete(target);
  }

  disconnect() {
    this.elements.clear();
  }

  takeRecords(): IntersectionObserverEntry[] {
    return [];
  }

  trigger(isIntersecting: boolean) {
    const entries = [...this.elements].map(target => ({ isIntersecting, target }) as IntersectionObserverEntry);
    this.callback(entries, this as unknown as IntersectionObserver);
  }
}

function stubWidgetSession() {
  app.plugins = [plugin];
  vi.spyOn(app, 'pluginWidgetSession').mockResolvedValue(session);
  vi.spyOn(app, 'pluginWidgetHtml').mockResolvedValue('<html><body></body></html>');
  vi.spyOn(app, 'releasePluginUiSession').mockResolvedValue();
}

function stubPluginTools(tools: PluginTool[] = pluginTools) {
  return vi.spyOn(app, 'pluginTools').mockResolvedValue({ plugin, tools });
}

function placeInAppShell(container: HTMLElement) {
  const shell = document.createElement('div');
  shell.className = 'app-shell';
  const sidebar = document.createElement('aside');
  sidebar.id = 'test-sidebar';
  const main = document.createElement('div');
  main.className = 'app-main';
  const topbar = document.createElement('header');
  topbar.id = 'test-topbar';
  const content = document.createElement('div');
  content.className = 'app-content';
  const other = document.createElement('div');
  other.id = 'test-other-message';
  const alreadyInert = document.createElement('div');
  alreadyInert.id = 'test-already-inert';
  alreadyInert.setAttribute('inert', '');
  content.append(other, alreadyInert, container);
  main.append(topbar, content);
  shell.append(sidebar, main);
  document.body.append(shell);
  shells.push(shell);
  return { shell, sidebar, main, content, topbar, other, alreadyInert };
}

async function renderReady(widgetPart: WidgetPart = widget) {
  stubWidgetSession();
  const result = render(PluginWidget, { props: { widget: widgetPart, messageId: 'm1' } });
  await waitFor(() => expect(result.container.querySelector('.plugin-widget-frame')).not.toBeNull());
  await waitFor(() => expect(result.container.querySelector('[aria-label="View widget fullscreen"]')).not.toBeNull());
  return result;
}

beforeEach(() => {
  app.plugins = [];
  app.selectedConversationId = 'c1';
  document.body.style.overflow = '';
  bridgeCapture.deps = null;
  clearWidgetHtmlCache();
  clearWidgetConsent();
  clearWidgetLinkAttribution();
  clearWidgetLinkThrottle();
  toasts.clear();
  if (confirmDialog.open) confirmDialog.cancel();
  // Every widget warms the discovery read; keep that local in tests.
  vi.spyOn(app, 'pluginTools').mockResolvedValue({ plugin, tools: pluginTools });
});

afterEach(() => {
  closeGate.promise = null;
  cleanup();
  for (const shell of shells.splice(0)) shell.remove();
  document.body.style.overflow = '';
  app.plugins = [];
  clearWidgetHtmlCache();
  clearWidgetConsent();
  clearWidgetLinkAttribution();
  clearWidgetLinkThrottle();
  toasts.clear();
  if (confirmDialog.open) confirmDialog.cancel();
  vi.unstubAllGlobals();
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

describe('PluginWidget chrome', () => {
  it('validates the declared domain with the discovery host rule', () => {
    expect(validPluginDomain('widgets.example.com')).toBe(true);
    expect(validPluginDomain('localhost')).toBe(true);
    expect(validPluginDomain('https://widgets.example.com')).toBe(false);
    expect(validPluginDomain('widgets.example.com/path')).toBe(false);
    expect(validPluginDomain('widgets.example.com:8443')).toBe(false);
    expect(validPluginDomain('Widgets.Example.com')).toBe(false);
    expect(validPluginDomain('.example.com')).toBe(false);
    expect(validPluginDomain('example.com.')).toBe(false);
    expect(validPluginDomain('example..com')).toBe(false);
    expect(validPluginDomain('exa mple.com')).toBe(false);
    expect(validPluginDomain('')).toBe(false);
  });

  it('shows the plugin name and a validated domain without the kicker', () => {
    app.plugins = [plugin];
    const { container } = render(PluginWidget, {
      props: { widget: { ...widget, ui_meta: { prefers_border: true, domain: 'widgets.example.com' } } }
    });
    expect(container.querySelector('.plugin-widget-kicker')).toBeNull();
    expect(container.querySelector('.plugin-widget-head')?.textContent).not.toContain('Plugin widget');
    expect(container.textContent).toContain('Widget by Fixture weather');
    const domain = container.querySelector('.plugin-widget-domain');
    expect(domain?.textContent).toBe('widgets.example.com');
    expect(domain?.getAttribute('dir')).toBe('ltr');
  });

  it('drops an invalid domain instead of rendering a URL or path', () => {
    app.plugins = [plugin];
    const url = render(PluginWidget, {
      props: { widget: { ...widget, ui_meta: { domain: 'https://widgets.example.com/ui' } } }
    });
    expect(url.container.querySelector('.plugin-widget-domain')).toBeNull();
    expect(url.container.querySelector('.plugin-widget-head')?.textContent).not.toContain('https://');
    cleanup();

    const path = render(PluginWidget, {
      props: { widget: { ...widget, ui_meta: { domain: 'widgets.example.com/ui' } } }
    });
    expect(path.container.querySelector('.plugin-widget-domain')).toBeNull();
  });

  it('applies flush chrome when prefers_border is false', () => {
    app.plugins = [plugin];
    const { container } = render(PluginWidget, {
      props: { widget: { ...widget, ui_meta: { prefers_border: false } } }
    });
    expect(container.querySelector('.plugin-widget')?.classList.contains('plugin-widget--flush')).toBe(true);
    cleanup();

    const bordered = render(PluginWidget, {
      props: { widget: { ...widget, ui_meta: { prefers_border: true } } }
    });
    expect(bordered.container.querySelector('.plugin-widget')?.classList.contains('plugin-widget--flush')).toBe(false);
  });

  it('uses the compact default height and keeps the minimum', () => {
    expect(DEFAULT_WIDGET_HEIGHT).toBe(240);
    expect(MIN_WIDGET_HEIGHT).toBe(120);
  });

  it('does not render the former Live badge', async () => {
    const { container } = await renderReady();
    expect(container.querySelector('.badge--accent')?.textContent ?? '').not.toContain('Live');
    expect(container.textContent).not.toContain('Live');
  });
});

describe('PluginWidget fullscreen dialog', () => {
  it('inerts the background, locks body scroll, traps Tab, and restores on exit', async () => {
    const { container, getByRole } = await renderReady();
    const chrome = placeInAppShell(container);
    document.body.style.overflow = 'auto';

    const widgetElement = container.querySelector('.plugin-widget') as HTMLElement;
    const frame = container.querySelector('.plugin-widget-frame') as HTMLIFrameElement;
    const button = getByRole('button', { name: 'View widget fullscreen' });

    await fireEvent.click(button);
    await tick();
    await waitFor(() => expect(document.activeElement).toBe(widgetElement));

    expect(widgetElement.classList.contains('plugin-widget--fullscreen')).toBe(true);
    expect(widgetElement.getAttribute('role')).toBe('dialog');
    expect(widgetElement.getAttribute('aria-labelledby')).toBe(
      container.querySelector('.plugin-widget-name')?.id
    );
    expect(widgetElement.getAttribute('aria-label')).toBeNull();
    expect(document.body.style.overflow).toBe('hidden');

    expect(chrome.sidebar.hasAttribute('inert')).toBe(true);
    expect(chrome.topbar.hasAttribute('inert')).toBe(true);
    expect(chrome.other.hasAttribute('inert')).toBe(true);
    expect(chrome.alreadyInert.hasAttribute('inert')).toBe(true);
    // The widget's own ancestor chain stays interactive.
    expect(chrome.content.hasAttribute('inert')).toBe(false);
    expect(chrome.main.hasAttribute('inert')).toBe(false);
    expect(chrome.shell.hasAttribute('inert')).toBe(false);
    expect(widgetElement.hasAttribute('inert')).toBe(false);

    // Shift+Tab from the first host element wraps to the last (the iframe).
    await fireEvent.keyDown(widgetElement, { key: 'Tab', shiftKey: true });
    expect(document.activeElement).toBe(frame);
    // Tab from the last host element wraps to the first host control (Reload).
    await fireEvent.keyDown(frame, { key: 'Tab' });
    expect(document.activeElement).toBe(getByRole('button', { name: 'Reload widget' }));

    await fireEvent.keyDown(window, { key: 'Escape' });
    await tick();
    await waitFor(() => expect(document.activeElement).toBe(button));

    expect(widgetElement.classList.contains('plugin-widget--fullscreen')).toBe(false);
    expect(document.body.style.overflow).toBe('auto');
    expect(chrome.sidebar.hasAttribute('inert')).toBe(false);
    expect(chrome.topbar.hasAttribute('inert')).toBe(false);
    expect(chrome.other.hasAttribute('inert')).toBe(false);
    // A sibling that was already inert keeps its original state.
    expect(chrome.alreadyInert.hasAttribute('inert')).toBe(true);
  });

  it('restores inert state and scroll lock on unmount', async () => {
    const { container, getByRole, unmount } = await renderReady();
    const chrome = placeInAppShell(container);
    document.body.style.overflow = 'auto';
    const button = getByRole('button', { name: 'View widget fullscreen' });

    await fireEvent.click(button);
    await tick();
    expect(chrome.sidebar.hasAttribute('inert')).toBe(true);
    expect(document.body.style.overflow).toBe('hidden');

    unmount();
    await tick();
    expect(chrome.sidebar.hasAttribute('inert')).toBe(false);
    expect(document.body.style.overflow).toBe('auto');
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

  it('lazy-mounts a stored widget only when it nears the viewport', async () => {
    stubWidgetSession();
    const sessionSpy = vi.spyOn(app, 'pluginWidgetSession');
    vi.stubGlobal('IntersectionObserver', FakeIntersectionObserver);
    FakeIntersectionObserver.instances = [];
    const message: Message = {
      id: 'm-offscreen',
      conversation_id: 'c1',
      branch_id: 'b1',
      parent_id: null,
      role: 'assistant',
      content_json: JSON.stringify([{ type: 'text', text: 'Weather follows.' }, widget]),
      created_at_ms: 1
    };
    const { container } = render(MessageItem, { props: { message } });
    await tick();

    expect(container.querySelector('.lazy-mount-placeholder')).not.toBeNull();
    expect(container.querySelector('.lazy-mount-placeholder')?.getAttribute('aria-busy')).toBe('true');
    expect(container.querySelector('.plugin-widget')).toBeNull();
    expect(sessionSpy).not.toHaveBeenCalled();

    FakeIntersectionObserver.instances[0].trigger(true);
    await waitFor(() => expect(container.querySelector('.plugin-widget-frame')).not.toBeNull());
    expect(sessionSpy).toHaveBeenCalledTimes(1);
  });

  it('shares one HTML request across two widgets from one plugin', async () => {
    stubWidgetSession();
    const htmlSpy = vi.spyOn(app, 'pluginWidgetHtml').mockResolvedValue('<html><body></body></html>');
    const message: Message = {
      id: 'm-shared',
      conversation_id: 'c1',
      branch_id: 'b1',
      parent_id: null,
      role: 'assistant',
      content_json: JSON.stringify([
        { type: 'text', text: 'Two widgets.' },
        { ...widget, widget_id: 'call_a' },
        { ...widget, widget_id: 'call_b' }
      ]),
      created_at_ms: 1
    };
    const { container } = render(MessageItem, { props: { message } });
    await waitFor(() => expect(container.querySelectorAll('.plugin-widget-frame')).toHaveLength(2));
    expect(htmlSpy).toHaveBeenCalledTimes(1);
  });

  it('does not cache a failed widget HTML fetch', async () => {
    app.plugins = [plugin];
    vi.spyOn(app, 'pluginWidgetSession').mockResolvedValue(session);
    const htmlSpy = vi
      .spyOn(app, 'pluginWidgetHtml')
      .mockRejectedValueOnce(new Error('plugin unreachable'))
      .mockResolvedValueOnce('<html><body></body></html>');

    const first = render(PluginWidget, { props: { widget, messageId: 'm-fail' } });
    await waitFor(() => expect(first.container.textContent).toContain('plugin unreachable'));
    first.unmount();

    const second = render(PluginWidget, { props: { widget, messageId: 'm-retry' } });
    await waitFor(() => expect(second.container.querySelector('.plugin-widget-frame')).not.toBeNull());
    expect(htmlSpy).toHaveBeenCalledTimes(2);
  });
});

describe('PluginWidget busy sandbox', () => {
  const busy = () => new ApiRequestError(429, 'sandbox_busy', 'The widget sandbox is busy. Retry in a moment.', 0);

  it('retries once automatically after retry_after_ms, then shows Retry', async () => {
    app.plugins = [plugin];
    const sessionSpy = vi
      .spyOn(app, 'pluginWidgetSession')
      .mockRejectedValueOnce(busy())
      .mockRejectedValueOnce(busy());
    vi.spyOn(app, 'pluginWidgetHtml').mockResolvedValue('<html><body></body></html>');

    const { container } = render(PluginWidget, { props: { widget } });
    await waitFor(() => expect(container.textContent).toContain('The widget sandbox is busy. Retry in a moment.'));
    expect(sessionSpy).toHaveBeenCalledTimes(2);
    expect(container.textContent).not.toContain('Widget unavailable');
    const retry = container.querySelector('.plugin-widget-busy button') as HTMLButtonElement;
    expect(retry.textContent).toContain('Retry');

    sessionSpy.mockResolvedValue(session);
    await fireEvent.click(retry);
    await waitFor(() => expect(container.querySelector('.plugin-widget-frame')).not.toBeNull());
    expect(sessionSpy).toHaveBeenCalledTimes(3);
  });

  it('succeeds on the automatic retry after a busy response', async () => {
    app.plugins = [plugin];
    const sessionSpy = vi
      .spyOn(app, 'pluginWidgetSession')
      .mockRejectedValueOnce(busy())
      .mockResolvedValueOnce(session);
    vi.spyOn(app, 'pluginWidgetHtml').mockResolvedValue('<html><body></body></html>');

    const { container } = render(PluginWidget, { props: { widget } });
    await waitFor(() => expect(container.querySelector('.plugin-widget-frame')).not.toBeNull());
    expect(sessionSpy).toHaveBeenCalledTimes(2);
    expect(container.textContent).not.toContain('The widget sandbox is busy.');
  });

  it('releases the session when the widget unmounts', async () => {
    stubWidgetSession();
    const releaseSpy = vi.spyOn(app, 'releasePluginUiSession');
    const { container, unmount } = render(PluginWidget, { props: { widget } });
    await waitFor(() => expect(container.querySelector('.plugin-widget-frame')).not.toBeNull());
    unmount();
    await waitFor(() => expect(releaseSpy).toHaveBeenCalledWith('fixture', 'session-token'));
  });

  it('releases a session token that arrives after the widget unmounts', async () => {
    app.plugins = [plugin];
    let resolveSession!: (value: PluginUiSession) => void;
    const pending = new Promise<PluginUiSession>(resolve => { resolveSession = resolve; });
    const sessionSpy = vi.spyOn(app, 'pluginWidgetSession').mockReturnValue(pending);
    vi.spyOn(app, 'pluginWidgetHtml').mockResolvedValue('<html><body></body></html>');
    const releaseSpy = vi.spyOn(app, 'releasePluginUiSession').mockResolvedValue();
    const { container, unmount } = render(PluginWidget, { props: { widget } });
    await waitFor(() => expect(sessionSpy).toHaveBeenCalledTimes(1));

    unmount();
    resolveSession(session);

    await waitFor(() => expect(releaseSpy).toHaveBeenCalledWith('fixture', 'session-token'));
    expect(container.querySelector('iframe')).toBeNull();
  });

  it('does not let a stale teardown clear a newer session iframe', async () => {
    const { container } = await renderReady();
    let releaseClose!: () => void;
    closeGate.promise = new Promise<void>(resolve => { releaseClose = resolve; });

    bridgeCapture.deps!.onTeardown();
    await waitFor(() => expect(container.querySelector('iframe')).toBeNull());
    const reload = container.querySelector('[aria-label="Reload widget"]') as HTMLButtonElement;
    await fireEvent.click(reload);
    await waitFor(() => expect(container.querySelector('.plugin-widget-frame')).not.toBeNull());

    releaseClose();
    await new Promise(resolve => setTimeout(resolve, 20));
    expect(container.querySelector('.plugin-widget-frame')).not.toBeNull();
    expect(container.querySelector('.plugin-widget-closed')).toBeNull();
  });

  it('bounds a hung teardown close with the teardown timeout', async () => {
    const { container } = await renderReady();
    closeGate.promise = new Promise<void>(() => {});
    bridgeCapture.deps!.onTeardown();
    await waitFor(() => expect(container.querySelector('.plugin-widget-closed')).not.toBeNull(), { timeout: 2500 });
  });
});

describe('PluginWidget tool consent', () => {
  it('shows the tool, preview, plugin, domains, badge, and chat scope before the click', async () => {
    stubWidgetSession();
    stubPluginTools();
    await renderReady();

    const decision = bridgeCapture.deps!.confirmCall({
      tool: 'get_weather',
      preview: '{"location": "Berlin"}',
      destructive: false,
      readOnly: true
    });
    await waitFor(() => expect(confirmDialog.open).toBe(true));

    expect(confirmDialog.message).toContain('“Fixture weather” widget wants to call “get_weather”');
    expect(confirmDialog.message).toContain('Safety: Read-only');
    expect(confirmDialog.message).toContain('Declared network domains: https://api.example.com');
    expect(confirmDialog.message).toContain('Allow in this chat');
    expect(confirmDialog.message).toContain('Arguments:');
    expect(confirmDialog.message).toContain('"location": "Berlin"');
    expect(confirmDialog.confirmLabel).toBe('Allow once');
    expect(confirmDialog.cancelLabel).toBe('Deny');
    expect(confirmDialog.optionLabel).toBe('Allow in this chat');

    confirmDialog.optionChecked = true;
    confirmDialog.accept();
    await expect(decision).resolves.toBe('chat');
  });

  it('returns once without the scope option and deny on cancel', async () => {
    stubWidgetSession();
    stubPluginTools();
    await renderReady();

    const once = bridgeCapture.deps!.confirmCall({
      tool: 'get_weather',
      preview: '{}',
      destructive: false,
      readOnly: true
    });
    await waitFor(() => expect(confirmDialog.open).toBe(true));
    confirmDialog.accept();
    await expect(once).resolves.toBe('once');

    const denied = bridgeCapture.deps!.confirmCall({
      tool: 'get_weather',
      preview: '{}',
      destructive: false,
      readOnly: true
    });
    await waitFor(() => expect(confirmDialog.open).toBe(true));
    confirmDialog.cancel();
    await expect(denied).resolves.toBe('deny');
  });

  it('never offers the chat scope for a destructive call', async () => {
    stubWidgetSession();
    stubPluginTools();
    await renderReady();

    const decision = bridgeCapture.deps!.confirmCall({
      tool: 'delete_booking',
      preview: '{"id":"booking-1"}',
      destructive: true,
      readOnly: false
    });
    await waitFor(() => expect(confirmDialog.open).toBe(true));

    expect(confirmDialog.message).toContain('Safety: Consequential');
    expect(confirmDialog.message).toContain('never remembered');
    expect(confirmDialog.optionLabel).toBe('');
    expect(confirmDialog.confirmLabel).toBe('Allow once');
    expect(confirmDialog.danger).toBe(true);

    confirmDialog.accept();
    await expect(decision).resolves.toBe('once');
  });

  it('resolves the annotation hints used by the bridge', async () => {
    stubWidgetSession();
    stubPluginTools();
    await renderReady();

    await expect(bridgeCapture.deps!.toolHints?.('get_weather')).resolves.toEqual({
      description: 'Current weather for a place.',
      annotations: { readOnlyHint: true, idempotentHint: true }
    });
    await expect(bridgeCapture.deps!.toolHints?.('missing_tool')).resolves.toBeUndefined();
  });

  it('retries discovery after a failed lookup instead of caching an empty list', async () => {
    stubWidgetSession();
    vi.mocked(app.pluginTools)
      .mockRejectedValueOnce(new Error('plugin offline'))
      .mockResolvedValue({ plugin, tools: pluginTools });
    const { container } = render(PluginWidget, { props: { widget, messageId: 'm1' } });
    await waitFor(() => expect(container.querySelector('[aria-label="View widget fullscreen"]')).not.toBeNull());
    expect(vi.mocked(app.pluginTools)).toHaveBeenCalledTimes(1);

    await expect(bridgeCapture.deps!.toolHints?.('get_weather')).resolves.toEqual({
      description: 'Current weather for a place.',
      annotations: { readOnlyHint: true, idempotentHint: true }
    });
    expect(vi.mocked(app.pluginTools)).toHaveBeenCalledTimes(2);
  });
});

describe('PluginWidget link attribution and logs', () => {
  it('announces a first open with the plugin name and origin', async () => {
    stubWidgetSession();
    await renderReady();

    bridgeCapture.deps!.linkOpened('https://example.com');
    expect(toasts.items[toasts.items.length - 1]?.message).toBe('Plugin “Fixture weather” opened https://example.com.');
  });

  it('returns null when the browser blocks the popup', async () => {
    await renderReady();
    vi.spyOn(window, 'open').mockReturnValue(null);
    expect(bridgeCapture.deps!.openLink('https://example.com')).toBeNull();
  });

  it('opens the target directly and drops the opener', async () => {
    await renderReady();
    const openedWindow = { opener: window as Window | null };
    const openSpy = vi.spyOn(window, 'open').mockReturnValue(openedWindow as unknown as Window);

    expect(bridgeCapture.deps!.openLink('https://example.com/weather')).toBe(openedWindow);
    expect(openSpy).toHaveBeenCalledWith('https://example.com/weather', '_blank');
    expect(openedWindow.opener).toBeNull();
  });

  it('keeps the widget log lines local and shows the last three in the closed card', async () => {
    const { container } = await renderReady();
    const debug = vi.spyOn(console, 'debug').mockImplementation(() => {});
    for (const line of ['first-entry', 'second-entry', 'third-entry', 'fourth-entry']) {
      bridgeCapture.deps!.log('info', line);
    }
    // A dev-only console line; there is no server log path for widget logging.
    expect(debug).toHaveBeenCalledTimes(4);

    bridgeCapture.deps!.onTeardown();
    await waitFor(() => expect(container.querySelector('.plugin-widget-closed')).not.toBeNull());

    const details = container.querySelector('.plugin-widget-closed details');
    expect(details?.querySelector('summary')?.textContent).toBe('Widget log');
    const entries = details?.querySelectorAll('li') ?? [];
    expect(entries).toHaveLength(3);
    expect(entries[0].textContent).toContain('second-entry');
    expect(entries[1].textContent).toContain('third-entry');
    expect(entries[2].textContent).toContain('fourth-entry');
  });

  it('shows retained log lines in the fallback card behind details', () => {
    const { container } = render(PluginWidgetFallback, {
      props: {
        pluginName: 'Fixture weather',
        message: 'The plugin is unavailable.',
        logEntries: [
          { level: 'info', message: 'first-entry' },
          { level: 'warning', message: 'second-entry' },
          { level: 'error', message: 'third-entry' },
          { level: 'info', message: 'fourth-entry' }
        ]
      }
    });
    const details = container.querySelector('details');
    expect(details?.querySelector('summary')?.textContent).toBe('Widget log');
    const entries = details?.querySelectorAll('li') ?? [];
    expect(entries).toHaveLength(3);
    expect(entries[0].textContent).toContain('second-entry');
    expect(entries[2].textContent).toContain('fourth-entry');
  });

  it('omits the log block when no widget logging was retained', () => {
    const { container } = render(PluginWidgetFallback, {
      props: { pluginName: 'Fixture weather', message: 'The plugin is unavailable.' }
    });
    expect(container.querySelector('details')).toBeNull();
  });
});

describe('PluginWidget closed state', () => {
  function requestTeardown() {
    const onTeardown = bridgeCapture.deps?.onTeardown;
    expect(onTeardown).toBeTypeOf('function');
    onTeardown?.();
  }

  it('shows a closed card instead of the unavailable card when the plugin requests teardown', async () => {
    const { container } = await renderReady();
    requestTeardown();
    await waitFor(() => expect(container.querySelector('.plugin-widget-closed')).not.toBeNull());

    const closed = container.querySelector('.plugin-widget-closed');
    expect(closed?.textContent).toContain('Widget closed');
    expect(closed?.textContent).toContain('Widget by Fixture weather');
    expect(container.textContent).not.toContain('Widget unavailable');
    expect(container.querySelector('.plugin-widget-fallback')).toBeNull();
    expect(container.querySelector('iframe')).toBeNull();
    // The answer text and the structured rows stay readable.
    expect(closed?.textContent).toContain('18 C and cloudy in Berlin.');
    const table = closed?.querySelector('.plugin-widget-fallback-table');
    expect(table?.textContent).toContain('temperature');
    expect(table?.textContent).toContain('18');
  });

  it('announces the closed state with role="status"', async () => {
    const { container } = await renderReady();
    requestTeardown();
    await waitFor(() => expect(container.querySelector('.plugin-widget-closed [role="status"]')).not.toBeNull());
    expect(container.querySelector('.plugin-widget-closed [role="status"]')?.textContent).toContain('Widget closed');
  });

  it('reopens with a fresh session without calling a tool', async () => {
    const { container, getByRole, queryByRole } = await renderReady();
    const sessionSpy = vi.spyOn(app, 'pluginWidgetSession');
    const toolSpy = vi.spyOn(app, 'callPluginWidgetTool');
    const releaseSpy = vi.spyOn(app, 'releasePluginUiSession');

    requestTeardown();
    await waitFor(() => expect(container.querySelector('.plugin-widget-closed')).not.toBeNull());
    expect(releaseSpy).toHaveBeenCalledWith('fixture', 'session-token');
    // Closed is not a failure and offers no Reload control of its own.
    expect(queryByRole('button', { name: 'Reload widget' })).toBeNull();

    await fireEvent.click(getByRole('button', { name: 'Reopen' }));
    await waitFor(() => expect(container.querySelector('.plugin-widget-frame')).not.toBeNull());
    expect(sessionSpy).toHaveBeenCalledTimes(2);
    expect(toolSpy).not.toHaveBeenCalled();
    expect(container.querySelector('.plugin-widget-closed')).toBeNull();
    expect(container.textContent).not.toContain('Widget unavailable');
  });

  it('offers Reload in the fallback state', async () => {
    app.plugins = [{ ...plugin, enabled: false, connected: false }];
    const { container, getByRole } = render(PluginWidget, { props: { widget } });
    await waitFor(() => expect(container.textContent).toContain('Widget unavailable'));
    expect(getByRole('button', { name: 'Reload widget' })).toBeTruthy();
  });

  it('reloads with a fresh session without a tool call or a part change', async () => {
    app.plugins = [plugin];
    const sessionSpy = vi.spyOn(app, 'pluginWidgetSession').mockResolvedValue(session);
    const htmlSpy = vi.spyOn(app, 'pluginWidgetHtml').mockResolvedValue('<html><body></body></html>');
    vi.spyOn(app, 'releasePluginUiSession').mockResolvedValue();
    const toolSpy = vi.spyOn(app, 'callPluginWidgetTool');

    const message: Message = {
      id: 'm-reload',
      conversation_id: 'c1',
      branch_id: 'b1',
      parent_id: null,
      role: 'assistant',
      content_json: JSON.stringify([{ type: 'text', text: 'The weather is mild.' }, widget]),
      created_at_ms: 1
    };
    const contentBefore = message.content_json;

    const { container, getByRole } = render(MessageItem, { props: { message } });
    await waitFor(() => expect(container.querySelector('.plugin-widget-frame')).not.toBeNull());
    await waitFor(() => expect(container.querySelector('[aria-label="View widget fullscreen"]')).not.toBeNull());

    await fireEvent.click(getByRole('button', { name: 'Reload widget' }));
    await waitFor(() => expect(sessionSpy).toHaveBeenCalledTimes(2));
    await waitFor(() => expect(container.querySelector('.plugin-widget-frame')).not.toBeNull());

    expect(toolSpy).not.toHaveBeenCalled();
    // Reload reuses the shared HTML cache; it does not force a server refresh.
    expect(htmlSpy).toHaveBeenCalledTimes(1);
    // The stored widget part is untouched.
    expect(message.content_json).toBe(contentBefore);
    expect(app.messageWidgets(message.content_json)).toEqual([widget]);
    expect(container.textContent).toContain('The weather is mild.');
  });
});

describe('PluginWidget loopback guard', () => {
  /** Replace `window.location` for one test; the returned function restores it. */
  function stubHostname(hostname: string): () => void {
    const original = window.location;
    Object.defineProperty(window, 'location', {
      configurable: true,
      value: {
        hostname,
        href: `http://${hostname}:4173/`,
        origin: `http://${hostname}:4173`,
        protocol: 'http:',
        port: '4173',
        pathname: '/',
        search: '',
        hash: ''
      }
    });
    return () => {
      Object.defineProperty(window, 'location', { configurable: true, value: original });
    };
  }

  it('explains the localhost requirement off loopback and makes no request', async () => {
    app.plugins = [plugin];
    const sessionSpy = vi.spyOn(app, 'pluginWidgetSession');
    const htmlSpy = vi.spyOn(app, 'pluginWidgetHtml');
    const toolsSpy = vi.mocked(app.pluginTools);
    toolsSpy.mockClear();
    const restore = stubHostname('192.168.1.20');
    try {
      const { container } = render(PluginWidget, { props: { widget, messageId: 'm1' } });
      await waitFor(() =>
        expect(container.textContent).toContain('Plugin widgets require opening EggUI at localhost.')
      );
      expect(sessionSpy).not.toHaveBeenCalled();
      expect(htmlSpy).not.toHaveBeenCalled();
      expect(toolsSpy).not.toHaveBeenCalled();
      expect(container.querySelector('iframe')).toBeNull();
      // Retrying cannot succeed from a LAN origin, so no retry control appears.
      expect(container.textContent).not.toContain('Retry widget');
      // The readable fallback keeps the tool text.
      expect(container.textContent).toContain('18 C and cloudy in Berlin.');
    } finally {
      restore();
    }
  });

  it('proceeds normally from localhost', async () => {
    expect(window.location.hostname).toBe('localhost');
    const { container } = await renderReady();
    expect(container.querySelector('.plugin-widget-frame')).not.toBeNull();
    expect(app.pluginWidgetSession).toHaveBeenCalledTimes(1);
  });
});
