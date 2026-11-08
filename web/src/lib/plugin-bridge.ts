import type { PluginCallResult } from './api';
import { boundedJsonPreview, isDestructiveTool, MAX_WIDGET_HEIGHT, MIN_WIDGET_HEIGHT } from './plugins';
import type { PluginCsp } from './api';

/** Sandbox flags for the loopback proxy document. The proxy owns the inner frame. */
export const WIDGET_PROXY_SANDBOX = 'allow-scripts allow-same-origin allow-forms';
export const WIDGET_INIT_TIMEOUT_MS = 15_000;
export const WIDGET_TEARDOWN_TIMEOUT_MS = 1_000;

export type HostDisplayMode = 'inline' | 'fullscreen';

export type CallToolParams = { name: string; arguments?: Record<string, unknown> };
export type OpenLinkParams = { url: string };
export type DisplayModeParams = { mode: string };
export type MessageParams = { content?: unknown };

/** The narrow surface of `AppBridge` this module drives, so tests can fake it. */
export interface WidgetBridge {
  oninitialized?: (() => void) | undefined;
  onsizechange?: ((params: { width?: number; height?: number }) => void) | undefined;
  oncalltool?: ((params: CallToolParams) => Promise<unknown>) | undefined;
  onmessage?: ((params: MessageParams) => Promise<Record<string, never>>) | undefined;
  onopenlink?: ((params: OpenLinkParams) => Promise<Record<string, never>>) | undefined;
  onrequestdisplaymode?: ((params: DisplayModeParams) => Promise<{ mode: HostDisplayMode }>) | undefined;
  onupdatemodelcontext?: ((params: unknown) => Promise<Record<string, never>>) | undefined;
  onloggingmessage?: ((params: { level?: string }) => void) | undefined;
  onrequestteardown?: (() => void) | undefined;
  connect(transport: unknown): Promise<void>;
  sendSandboxResourceReady(params: { html: string; csp?: PluginCsp & Record<string, unknown>; permissions?: Record<string, Record<string, never>> }): Promise<void>;
  sendToolInput(params: { arguments: Record<string, unknown> }): Promise<void>;
  sendToolResult(params: PluginCallResult): Promise<void>;
  sendHostContextChange(params: Record<string, unknown>): Promise<void> | void;
  teardownResource(params: Record<string, never>): Promise<unknown>;
  close(): Promise<void>;
}

export type WidgetBridgeDeps = {
  pluginId: string;
  pluginName: string;
  conversationId: string;
  input: Record<string, unknown>;
  toolResult: PluginCallResult;
  callTool: (tool: string, args: Record<string, unknown>) => Promise<PluginCallResult>;
  confirmCall: (info: { tool: string; preview: string; destructive: boolean }) => Promise<boolean>;
  openLink: (url: string) => void;
  /** Show the editable send-to-chat card; resolves true only after a confirmed send. */
  sendToChat: (text: string) => Promise<boolean>;
  setDisplayMode: (mode: HostDisplayMode) => void;
  setHeight: (height: number) => void;
  onTeardown: () => void;
  log: (message: string) => void;
};

const approvedWidgetTools = new Set<string>();

/** Reset per-conversation widget tool approvals. Exposed for tests and navigation. */
export function clearWidgetConsent(): void {
  approvedWidgetTools.clear();
}

export function clampWidgetHeight(value: unknown): number {
  if (typeof value !== 'number' || !Number.isFinite(value)) return MIN_WIDGET_HEIGHT;
  return Math.min(MAX_WIDGET_HEIGHT, Math.max(MIN_WIDGET_HEIGHT, Math.round(value)));
}

export function isAllowedLink(url: string): boolean {
  try {
    const parsed = new URL(url);
    return parsed.protocol === 'http:' || parsed.protocol === 'https:';
  } catch {
    return false;
  }
}

/** The proxy session origin; the app only frames this exact origin. */
export function sandboxOrigin(proxyUrl: string): string | null {
  try {
    const parsed = new URL(proxyUrl);
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') return null;
    return parsed.origin;
  } catch {
    return null;
  }
}

function boundedError(cause: unknown, fallback: string): Error {
  const message = cause instanceof Error ? cause.message : fallback;
  return new Error(Array.from(message).slice(0, 300).join(''));
}

/**
 * Wait for the proxy document to announce itself. The transport cannot be
 * connected before this because the ready notification is sent once on load.
 */
export function waitForSandboxProxyReady(options: {
  target: EventTarget;
  proxyWindow: () => Window | null;
  origin: string;
  timeoutMs?: number;
}): Promise<void> {
  const { target, proxyWindow, origin } = options;
  const timeoutMs = options.timeoutMs ?? WIDGET_INIT_TIMEOUT_MS;
  return new Promise((resolve, reject) => {
    let settled = false;
    const finish = (error?: Error) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      target.removeEventListener('message', listener as EventListener);
      if (error) reject(error);
      else resolve();
    };
    const listener = (event: MessageEvent) => {
      const frame = proxyWindow();
      if (!frame || event.source !== frame) return;
      if (event.origin !== origin) return;
      const data = event.data as { method?: unknown } | null;
      if (!data || typeof data !== 'object' || data.method !== 'ui/notifications/sandbox-proxy-ready') return;
      finish();
    };
    const timer = setTimeout(
      () => finish(new Error('The plugin sandbox did not become ready.')),
      timeoutMs
    );
    target.addEventListener('message', listener as EventListener);
  });
}

function withTimeout<T>(promise: Promise<T>, timeoutMs: number, message: string): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error(message)), timeoutMs);
    promise.then(
      value => { clearTimeout(timer); resolve(value); },
      error => { clearTimeout(timer); reject(error); }
    );
  });
}

/**
 * Wire every host handler on the bridge and expose the initialization gate.
 * Handlers are installed before `connect`, so the view's `ui/initialize`
 * request is answered by the bridge and the first notifications are not lost.
 */
export function installWidgetBridgeHandlers(bridge: WidgetBridge, deps: WidgetBridgeDeps): {
  initialized: Promise<void>;
  sendToolData: () => Promise<void>;
} {
  let resolveInitialized: (() => void) | null = null;
  let rejectInitialized: ((error: Error) => void) | null = null;
  const initialized = new Promise<void>((resolve, reject) => {
    resolveInitialized = resolve;
    rejectInitialized = reject;
  });

  bridge.oninitialized = () => {
    resolveInitialized?.();
    resolveInitialized = null;
    rejectInitialized = null;
  };
  bridge.onsizechange = params => {
    deps.setHeight(clampWidgetHeight(params?.height));
  };
  bridge.oncalltool = async (params) => {
    const name = typeof params?.name === 'string' ? params.name : '';
    if (!name) throw new Error('The widget requested a tool without a name.');
    const args = params?.arguments && typeof params.arguments === 'object' && !Array.isArray(params.arguments)
      ? params.arguments
      : {};
    const destructive = isDestructiveTool(name);
    const key = `${deps.conversationId}:${deps.pluginId}:${name}`;
    if (destructive || !approvedWidgetTools.has(key)) {
      const allowed = await deps.confirmCall({
        tool: name,
        preview: boundedJsonPreview(args),
        destructive
      });
      if (!allowed) throw new Error(`The plugin tool call “${name}” was not approved.`);
      if (!destructive) approvedWidgetTools.add(key);
    }
    const result = await deps.callTool(name, args);
    return result;
  };
  bridge.onmessage = async (params) => {
    const text = widgetMessageText(params);
    if (!text) throw new Error('The widget sent an empty message.');
    const sent = await deps.sendToChat(text);
    if (!sent) throw new Error('The widget message was not sent.');
    return {};
  };
  bridge.onopenlink = async (params) => {
    const url = typeof params?.url === 'string' ? params.url : '';
    if (!isAllowedLink(url)) throw new Error('Only http and https links can be opened.');
    deps.openLink(url);
    return {};
  };
  bridge.onrequestdisplaymode = async (params) => {
    const mode = params?.mode;
    if (mode !== 'inline' && mode !== 'fullscreen') {
      throw new Error('Only inline and fullscreen display modes are supported.');
    }
    deps.setDisplayMode(mode);
    return { mode };
  };
  bridge.onupdatemodelcontext = async () => {
    throw new Error('Updating model context from a widget is not supported.');
  };
  bridge.onloggingmessage = (params) => {
    const level = typeof params?.level === 'string' ? params.level.slice(0, 20) : 'unknown';
    deps.log(`${deps.pluginId}: ${level}`);
  };
  bridge.onrequestteardown = () => deps.onTeardown();

  const sendToolData = async () => {
    await bridge.sendToolInput({ arguments: deps.input });
    await bridge.sendToolResult(deps.toolResult);
  };

  return { initialized, sendToolData };
}

/**
 * Connect the bridge to the proxy window, hand it the HTML resource, and wait
 * for the view's `ui/notifications/initialized` notification.
 */
export async function startWidgetBridge(options: {
  bridge: WidgetBridge;
  transport: { close: () => Promise<void> };
  proxyWindow: Window;
  html: string;
  csp?: PluginCsp;
  permissions: Record<string, Record<string, never>>;
  initialized: Promise<void>;
  ready?: Promise<void>;
  timeoutMs?: number;
}): Promise<void> {
  const { bridge, transport, proxyWindow, html, csp, permissions, initialized } = options;
  try {
    if (options.ready) await options.ready;
    await bridge.connect(transport);
    await bridge.sendSandboxResourceReady({ html, csp, permissions });
    await withTimeout(initialized, options.timeoutMs ?? WIDGET_INIT_TIMEOUT_MS, 'The plugin widget did not initialize.');
  } catch (cause) {
    await transport.close().catch(() => {});
    await bridge.close().catch(() => {});
    throw boundedError(cause, 'The plugin widget could not start.');
  }
  // Keep the reference so a caller can attach cleanup; the proxy window is not
  // used again directly.
  void proxyWindow;
}

/** Extract the joined text from a `ui/message` request. */
export function widgetMessageText(params: unknown): string {
  if (!params || typeof params !== 'object') return '';
  const content = (params as { content?: unknown }).content;
  if (!Array.isArray(content)) return '';
  const parts: string[] = [];
  for (const block of content.slice(0, 16)) {
    if (!block || typeof block !== 'object') continue;
    const item = block as { type?: unknown; text?: unknown };
    if (item.type !== 'text' || typeof item.text !== 'string') continue;
    const text = item.text.trim();
    if (text) parts.push(Array.from(text).slice(0, 16_384).join(''));
  }
  return parts.join('\n').trim();
}

/** Map the app palette onto the MCP Apps theme vocabulary. */
export function hostTheme(themeName: string): 'light' | 'dark' {
  return themeName === 'light' ? 'light' : 'dark';
}
