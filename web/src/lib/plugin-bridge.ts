import type { PluginCallResult, PluginToolAnnotations } from './api';
import { boundedJsonPreview, isDestructiveTool, MAX_WIDGET_HEIGHT, MIN_WIDGET_HEIGHT } from './plugins';
import type { PluginCsp } from './api';
import { widgetLinkThrottle } from './link-throttle';

/** Sandbox flags for the loopback proxy document. The proxy owns the inner frame. */
export const WIDGET_PROXY_SANDBOX = 'allow-scripts allow-same-origin allow-forms';
export const WIDGET_INIT_TIMEOUT_MS = 15_000;
export const WIDGET_TEARDOWN_TIMEOUT_MS = 1_000;

export type HostDisplayMode = 'inline' | 'fullscreen';

export type SandboxColors = { background: string; text: string };

export type SandboxThemeValues = {
  theme: 'light' | 'dark';
  colors: SandboxColors;
};

export type CallToolParams = { name: string; arguments?: Record<string, unknown> };
export type OpenLinkParams = { url: string };
export type DisplayModeParams = { mode: string };
export type MessageParams = { content?: unknown };
export type LoggingParams = { level?: unknown; logger?: unknown; data?: unknown };

/** Result of one consent ask; a destructive call can only ever produce `once`. */
export type ConsentDecision = 'once' | 'chat' | 'deny';

/** Everything the consent dialog needs to describe one widget tool call. */
export type ConsentRequest = {
  tool: string;
  preview: string;
  destructive: boolean;
  readOnly: boolean;
};

/** Discovery hints for one tool, used to interpret its safety annotations. */
export type WidgetToolHints = {
  description?: string;
  annotations?: PluginToolAnnotations;
};

/** The narrow surface of `AppBridge` this module drives, so tests can fake it. */
export interface WidgetBridge {
  oninitialized?: (() => void) | undefined;
  onsizechange?: ((params: { width?: number; height?: number }) => void) | undefined;
  oncalltool?: ((params: CallToolParams) => Promise<unknown>) | undefined;
  onmessage?: ((params: MessageParams) => Promise<Record<string, never>>) | undefined;
  onopenlink?: ((params: OpenLinkParams) => Promise<Record<string, never>>) | undefined;
  onrequestdisplaymode?: ((params: DisplayModeParams) => Promise<{ mode: HostDisplayMode }>) | undefined;
  onupdatemodelcontext?: ((params: unknown) => Promise<Record<string, never>>) | undefined;
  onloggingmessage?: ((params: LoggingParams) => void) | undefined;
  onrequestteardown?: (() => void) | undefined;
  connect(transport: unknown): Promise<void>;
  sendSandboxResourceReady(params: {
    html: string;
    csp?: PluginCsp & Record<string, unknown>;
    permissions?: Record<string, Record<string, never>>;
    theme?: 'light' | 'dark';
    colors?: SandboxColors;
  }): Promise<void>;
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
  /** Stable per-widget key for link throttling; one message widget id. */
  widgetId: string;
  input: Record<string, unknown>;
  toolResult: PluginCallResult;
  callTool: (tool: string, args: Record<string, unknown>) => Promise<PluginCallResult>;
  confirmCall: (info: ConsentRequest) => Promise<ConsentDecision>;
  /** Return the opened window, or `null` when the browser blocked the popup. */
  openLink: (url: string) => Window | null | void;
  /** Show the one informational attribution toast for this plugin. */
  linkOpened: (origin: string) => void;
  /** Discovery metadata for a tool; a failed lookup is unknown, not a safe hint. */
  toolHints?: (tool: string) => Promise<WidgetToolHints | undefined> | WidgetToolHints | undefined;
  /** Show the editable send-to-chat card; resolves true only after a confirmed send. */
  sendToChat: (text: string) => Promise<boolean>;
  setDisplayMode: (mode: HostDisplayMode) => void;
  setHeight: (height: number) => void;
  onTeardown: () => void;
  log: (level: string, message: string) => void;
};

const approvedWidgetTools = new Set<string>();
const linkToastShown = new Set<string>();

/** Reset per-conversation widget tool approvals. Exposed for tests and navigation. */
export function clearWidgetConsent(): void {
  approvedWidgetTools.clear();
}

/** Reset first-open attribution. The caller also resets the throttle. */
export function clearWidgetLinkAttribution(): void {
  linkToastShown.clear();
}

export function clampWidgetHeight(value: unknown): number {
  if (typeof value !== 'number' || !Number.isFinite(value)) return MIN_WIDGET_HEIGHT;
  return Math.min(MAX_WIDGET_HEIGHT, Math.max(MIN_WIDGET_HEIGHT, Math.round(value)));
}

/** Scheme + host + port, with no path or query; `null` for a non-http(s) URL. */
export function linkOrigin(url: string): string | null {
  try {
    const parsed = new URL(url);
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') return null;
    return parsed.origin;
  } catch {
    return null;
  }
}

export function isAllowedLink(url: string): boolean {
  return linkOrigin(url) !== null;
}

/** Keep a widget log message bounded; never forward an unbounded payload. */
export function boundedLogMessage(value: unknown, limit = 200): string {
  let text = '';
  if (typeof value === 'string') {
    text = value;
  } else if (value !== undefined && value !== null) {
    try {
      text = JSON.stringify(value) ?? '';
    } catch {
      text = '[unreadable]';
    }
  }
  const chars = Array.from(text.trim());
  return chars.length > limit ? chars.slice(0, limit).join('') : chars.join('');
}

export function normalizeLogLevel(value: unknown): string {
  if (typeof value !== 'string') return 'info';
  const level = value.trim().toLowerCase();
  return level ? Array.from(level).slice(0, 20).join('') : 'info';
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
 * Discovery hints are advisory, but a failed lookup is not the same as a tool
 * with no annotations: keep the failure distinct so consent can stay
 * conservative instead of silently trusting the name heuristic alone.
 */
async function toolHintsFor(
  deps: WidgetBridgeDeps,
  name: string
): Promise<{ hints?: WidgetToolHints; failed: boolean }> {
  if (!deps.toolHints) return { failed: false };
  try {
    return { hints: await deps.toolHints(name) ?? undefined, failed: false };
  } catch {
    return { failed: true };
  }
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
    const lookup = await toolHintsFor(deps, name);
    const hints = lookup.hints;
    const annotations = hints?.annotations;
    const destructive = isDestructiveTool(name, hints?.description ?? '', annotations, !lookup.failed);
    const readOnly = !lookup.failed && annotations?.readOnlyHint === true;
    const key = `${deps.conversationId}:${deps.pluginId}:${name}`;
    if (destructive || !approvedWidgetTools.has(key)) {
      const decision = await deps.confirmCall({
        tool: name,
        preview: boundedJsonPreview(args),
        destructive,
        readOnly
      });
      if (decision === 'deny') throw new Error(`The plugin tool call “${name}” was not approved.`);
      // A destructive call is never remembered, even if a caller misreports
      // `chat`; only an explicit, non-destructive chat approval persists.
      if (decision === 'chat' && !destructive) approvedWidgetTools.add(key);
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
    const origin = linkOrigin(url);
    if (!origin) throw new Error('Only http and https links can be opened.');
    const widgetKey = `${deps.conversationId}:${deps.pluginId}:${deps.widgetId}`;
    if (!widgetLinkThrottle.allow(widgetKey, origin)) {
      throw new Error('Too many links opened; wait a moment.');
    }
    if (deps.openLink(url) === null) {
      throw new Error('The link could not be opened. Allow pop-ups for EggUI and try again.');
    }
    deps.log('info', `opened ${origin}`);
    const toastKey = `${deps.conversationId}:${deps.pluginId}`;
    if (!linkToastShown.has(toastKey)) {
      linkToastShown.add(toastKey);
      try {
        deps.linkOpened(origin);
      } catch {
        // Attribution is informational; the link already opened.
      }
    }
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
    const level = normalizeLogLevel(params?.level);
    const message = boundedLogMessage(params?.data ?? params?.logger ?? '');
    deps.log(level, message);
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
  /** Active app theme and validated `#rrggbb` colors for the base style. */
  theme?: 'light' | 'dark';
  colors?: SandboxColors;
  initialized: Promise<void>;
  ready?: Promise<void>;
  timeoutMs?: number;
}): Promise<void> {
  const { bridge, transport, proxyWindow, html, csp, permissions, initialized } = options;
  try {
    if (options.ready) await options.ready;
    await bridge.connect(transport);
    const payload: {
      html: string;
      csp?: PluginCsp;
      permissions: Record<string, Record<string, never>>;
      theme?: 'light' | 'dark';
      colors?: SandboxColors;
    } = { html, csp, permissions };
    if (options.theme === 'light' || options.theme === 'dark') payload.theme = options.theme;
    if (options.colors && isHexColor(options.colors.background) && isHexColor(options.colors.text)) {
      payload.colors = {
        background: options.colors.background.toLowerCase(),
        text: options.colors.text.toLowerCase()
      };
    }
    await bridge.sendSandboxResourceReady(payload);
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
  return themeName === 'light' || themeName === 'paper' || themeName === 'mint' || themeName === 'blush'
    ? 'light'
    : 'dark';
}

/**
 * `--bg` / `--text` tokens from `app.css`, as the literal `#rrggbb` values the
 * sandbox proxy requires. The style is a legibility floor, not a theme
 * contract: widgets should still read `hostContext.theme` and style
 * themselves.
 */
const SANDBOX_THEME_COLORS: Record<string, SandboxColors | undefined> = {
  light: { background: '#eaf1f6', text: '#0a1720' },
  dark: { background: '#000000', text: '#e8e8e4' },
  tidal: { background: '#071014', text: '#f0f6f5' },
  plum: { background: '#100b12', text: '#f7f1f8' },
  ember: { background: '#100d0a', text: '#f7f3ed' },
  pine: { background: '#08100d', text: '#f1f6f2' },
  azure: { background: '#060a12', text: '#e8ecf5' },
  scarlet: { background: '#140705', text: '#f2e9e6' },
  magenta: { background: '#160719', text: '#f2e9f2' },
  lime: { background: '#0b1104', text: '#eef2e4' },
  paper: { background: '#f4ecdc', text: '#2b2116' },
  mint: { background: '#e9f5ef', text: '#10261d' },
  blush: { background: '#f9e9ed', text: '#2e161f' },
  slate: { background: '#0d141c', text: '#e6eef5' }
};

const HEX_COLOR = /^#[0-9a-f]{6}$/i;

function isHexColor(value: unknown): value is string {
  return typeof value === 'string' && HEX_COLOR.test(value);
}

/** Theme and validated colors for the `sandbox-resource-ready` payload. */
export function sandboxTheme(themeName: string): SandboxThemeValues {
  const theme = hostTheme(themeName);
  const neutral: SandboxColors = theme === 'light'
    ? { background: '#ffffff', text: '#1a1a1a' }
    : { background: '#121212', text: '#f4f4f5' };
  const palette = SANDBOX_THEME_COLORS[themeName];
  const colors = palette && isHexColor(palette.background) && isHexColor(palette.text)
    ? { background: palette.background.toLowerCase(), text: palette.text.toLowerCase() }
    : neutral;
  return { theme, colors };
}
