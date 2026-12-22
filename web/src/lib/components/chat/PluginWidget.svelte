<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { Maximize2, Minimize2, RotateCw } from '@lucide/svelte';
  import { ApiRequestError, type PluginCallResult, type PluginTool, type PluginUiSession, type WidgetPart } from '../../api';
  import { app } from '../../app-state.svelte';
  import { confirmDialog } from '../../confirm.svelte';
  import {
    installWidgetBridgeHandlers,
    hostTheme,
    sandboxOrigin,
    sandboxTheme,
    startWidgetBridge,
    waitForSandboxProxyReady,
    WIDGET_PROXY_SANDBOX,
    WIDGET_TEARDOWN_TIMEOUT_MS,
    type HostDisplayMode,
    type WidgetBridge,
    type WidgetBridgeDeps
  } from '../../plugin-bridge';
  import {
    consentMessage,
    DEFAULT_WIDGET_HEIGHT,
    isLoopbackHost,
    MAX_WIDGET_HEIGHT,
    pluginDomains,
    SANDBOX_BUSY_RETRY_MS,
    fallbackTable,
    permissionsToObject,
    pluginLabel,
    toolSafetyLabel,
    validPluginDomain
  } from '../../plugins';
  import { theme } from '../../theme.svelte';
  import { toasts } from '../../toasts.svelte';
  import { loadWidgetHtml } from '../../widget-html-cache';
  import { appendWidgetLogEntry, type WidgetLogEntry } from '../../widget-log';
  import Button from '../ui/Button.svelte';
  import PluginWidgetFallback from './PluginWidgetFallback.svelte';
  import WidgetLogDetails from './WidgetLogDetails.svelte';

  let { widget, messageId = '' }: { widget: WidgetPart; messageId?: string } = $props();

  const hostVersion = '0.1.0';
  const BUSY_MESSAGE = 'The widget sandbox is busy. Retry in a moment.';
  const LOOPBACK_MESSAGE = 'Plugin widgets require opening EggUI at localhost.';

  const plugin = $derived(app.findPlugin(widget.plugin_id));
  const pluginName = $derived(pluginLabel(plugin, widget.plugin_id));
  const frameTitle = $derived(`Plugin widget: ${pluginName}`);
  // `content_text` is bounded to 64 KiB by `parseWidgetPart`; the closed card
  // reuses the fallback's text style so the answer stays readable.
  const closedTable = $derived(fallbackTable(widget.structured_content));
  const widgetNameId = $derived(
    `plugin-widget-name-${(messageId || 'live').replace(/[^A-Za-z0-9_-]/g, '-')}-${widget.widget_id.replace(/[^A-Za-z0-9_-]/g, '-')}`
  );
  // The declared hint is presentation only; show it only when it is a bare
  // lowercase host, never a URL or a path.
  const displayDomain = $derived(
    typeof widget.ui_meta.domain === 'string' && validPluginDomain(widget.ui_meta.domain)
      ? widget.ui_meta.domain
      : ''
  );

  let phase = $state<'loading' | 'ready' | 'fallback' | 'busy' | 'closed' | 'loopback'>('loading');
  let failure = $state('');
  let iframeSrc = $state('');
  let permissions = $state<string[]>([]);
  let sessionToken = $state('');
  let sessionPluginId = $state('');
  let sdk = $state<typeof import('@modelcontextprotocol/ext-apps/app-bridge')>();
  const allowAttribute = $derived(sdk ? sdk.buildAllowAttribute(permissionsToObject(permissions)) : '');
  let height = $state(DEFAULT_WIDGET_HEIGHT);
  let displayMode = $state<HostDisplayMode>('inline');
  let pendingText = $state('');
  let sendOpen = $state(false);
  /** Bounded, widget-local `ui/logging` ring; never leaves the browser. */
  let logEntries = $state<WidgetLogEntry[]>([]);
  let discoveredTools: PluginTool[] | null = null;
  let discoveredToolsRequest: Promise<PluginTool[] | null> | null = null;

  let iframeElement = $state<HTMLIFrameElement | undefined>();
  let containerElement = $state<HTMLDivElement | undefined>();
  let fullscreenButton = $state<HTMLButtonElement | undefined>();
  let bridge: WidgetBridge | null = null;
  let transport: { close: () => Promise<void> } | null = null;
  let initialized = false;
  let tornDown = false;
  let lifecycle = 0;
  let setupSequence = 0;
  let pendingResolve: ((value: boolean) => void) | null = null;
  let sessionAbort: AbortController | null = null;
  let lastWidth = 0;
  let resizeFrame = 0;
  let inertedSiblings: HTMLElement[] = [];
  let bodyOverflowBeforeFullscreen: string | null = null;

  function message(cause: unknown): string {
    if (cause instanceof Error && cause.message) return Array.from(cause.message).slice(0, 300).join('');
    return 'The plugin widget could not be loaded.';
  }

  /**
   * Discovery supplies the consent dialog's annotation badge and declared
   * domains. A success is cached for this mount; a failure is not cached as an
   * empty list, so the next lookup retries and safety checks stay conservative.
   */
  function loadPluginTools(): Promise<PluginTool[] | null> {
    if (discoveredTools) return Promise.resolve(discoveredTools);
    if (!discoveredToolsRequest) {
      discoveredToolsRequest = app.pluginTools(widget.plugin_id)
        .then(result => {
          if (!result) return null;
          discoveredTools = result.tools ?? [];
          return discoveredTools;
        })
        .catch(() => null)
        .finally(() => {
          discoveredToolsRequest = null;
        });
    }
    return discoveredToolsRequest;
  }

  function recordLog(level: string, entry: string) {
    logEntries = appendWidgetLogEntry(logEntries, { level, message: entry });
    if (import.meta.env.DEV) console.debug('[plugin widget]', level, entry);
  }

  /**
   * Open the link in a new tab and drop its opener immediately. The app document
   * already sends `Referrer-Policy: no-referrer`, so the navigation carries no
   * referrer. The `noopener`/`noreferrer` *features* cannot be used here: both
   * make `window.open` return `null` even when the tab opened, which would
   * report every successful link as a blocked popup. Opening directly keeps the
   * `null` return meaningful, so a blocked popup can be surfaced as an error.
   */
  function openExternalLink(url: string): Window | null {
    const opened = window.open(url, '_blank');
    if (!opened) return null;
    try {
      opened.opener = null;
    } catch {
      // A cross-origin WindowProxy may refuse the assignment; the tab is open
      // and the document referrer policy still applies.
    }
    return opened;
  }

  function fallback(reason: string) {
    failure = reason;
    phase = 'fallback';
    void teardown();
  }

  async function cachedHtml(pluginId: string, resourceId: string, signal: AbortSignal): Promise<string> {
    return loadWidgetHtml(
      pluginId,
      resourceId,
      fetchSignal => app.pluginWidgetHtml(pluginId, resourceId, fetchSignal),
      signal
    );
  }

  function isSandboxBusy(cause: unknown): cause is ApiRequestError {
    return cause instanceof ApiRequestError && cause.code === 'sandbox_busy';
  }

  function busyDelay(cause: ApiRequestError): number {
    return cause.retryAfterMs ?? SANDBOX_BUSY_RETRY_MS;
  }

  function waitFor(ms: number, signal: AbortSignal): Promise<void> {
    return new Promise(resolve => {
      if (signal.aborted) {
        resolve();
        return;
      }
      const finish = () => {
        clearTimeout(timer);
        signal.removeEventListener('abort', finish);
        resolve();
      };
      const timer = setTimeout(finish, Math.max(0, ms));
      signal.addEventListener('abort', finish, { once: true });
    });
  }

  /** Bound one teardown close so a stuck transport cannot block a new session. */
  function closeWithin(close: () => Promise<unknown>): Promise<void> {
    return new Promise<void>(resolve => {
      let done = false;
      const finish = () => {
        if (done) return;
        done = true;
        clearTimeout(timer);
        resolve();
      };
      const timer = setTimeout(finish, WIDGET_TEARDOWN_TIMEOUT_MS);
      try {
        Promise.resolve(close()).then(finish, finish);
      } catch {
        finish();
      }
    });
  }

  /**
   * Create one sandbox session. A typed busy response is retried once after
   * `retry_after_ms`; a second busy response becomes the visible retry state,
   * never the generic unavailable card.
   */
  async function acquireSession(pluginId: string, controller: AbortController): Promise<PluginUiSession | null> {
    let automaticAttempts = 0;
    while (true) {
      if (controller.signal.aborted) return null;
      try {
        const session = await app.pluginWidgetSession(pluginId, widget.resource_uri);
        if (controller.signal.aborted) {
          // The widget tore down while the session request was in flight; a
          // token that arrived after abort must be released, not leaked.
          void app.releasePluginUiSession(pluginId, session.token);
          return null;
        }
        return session;
      } catch (cause) {
        if (controller.signal.aborted) return null;
        if (!isSandboxBusy(cause)) {
          fallback(`${message(cause)} Reconnect the plugin in Settings, then retry.`);
          return null;
        }
        if (automaticAttempts >= 1) {
          phase = 'busy';
          return null;
        }
        automaticAttempts += 1;
        await waitFor(busyDelay(cause), controller.signal);
        if (controller.signal.aborted) return null;
      }
    }
  }

  function hostContext() {
    return {
      theme: hostTheme(theme.mode),
      platform: 'web' as const,
      displayMode,
      availableDisplayModes: ['inline', 'fullscreen'] as HostDisplayMode[],
      containerDimensions: {
        width: Math.max(240, Math.round(containerElement?.clientWidth || 720)),
        maxHeight: MAX_WIDGET_HEIGHT
      },
      locale: typeof navigator === 'undefined' ? 'en' : navigator.language || 'en',
      timeZone: (() => {
        try {
          return Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC';
        } catch {
          return 'UTC';
        }
      })()
    };
  }

  function toolResult(): PluginCallResult {
    const structured = widget.structured_content;
    return {
      content: widget.content_text ? [{ type: 'text', text: widget.content_text }] : [],
      structuredContent: structured !== null && typeof structured === 'object' && !Array.isArray(structured)
        ? structured as Record<string, unknown>
        : undefined,
      _meta: widget.meta,
      isError: false
    };
  }

  function requestSendToChat(text: string): Promise<boolean> {
    pendingResolve?.(false);
    pendingResolve = null;
    pendingText = text;
    sendOpen = true;
    return new Promise(resolve => {
      pendingResolve = resolve;
    });
  }

  async function confirmSendToChat() {
    const text = pendingText;
    const resolve = pendingResolve;
    pendingResolve = null;
    sendOpen = false;
    const sent = await app.sendWidgetText(text);
    resolve?.(sent);
    pendingText = '';
  }

  function dismissSendToChat() {
    const resolve = pendingResolve;
    pendingResolve = null;
    sendOpen = false;
    pendingText = '';
    resolve?.(false);
  }

  function widgetDeps(name: string): WidgetBridgeDeps {
    return {
      pluginId: widget.plugin_id,
      pluginName: name,
      conversationId: app.selectedConversationId || 'no-conversation',
      widgetId: widget.widget_id,
      input: widget.input,
      toolResult: toolResult(),
      callTool: (tool, args) => app.callPluginWidgetTool(widget.plugin_id, tool, args),
      toolHints: async tool => {
        const tools = await loadPluginTools();
        if (!tools) throw new Error('Plugin tool discovery is unavailable.');
        const found = tools.find(candidate => candidate.name === tool);
        return found ? { description: found.description, annotations: found.annotations ?? undefined } : undefined;
      },
      confirmCall: async info => {
        const tools = await loadPluginTools();
        const result = await confirmDialog.askWithOption({
          title: info.destructive ? 'Allow a consequential plugin tool call?' : 'Allow plugin tool call?',
          message: consentMessage({
            pluginName: name,
            tool: info.tool,
            label: toolSafetyLabel(info.destructive, info.readOnly),
            domains: pluginDomains(tools ?? []),
            preview: info.preview,
            destructive: info.destructive
          }),
          confirmLabel: 'Allow once',
          cancelLabel: 'Deny',
          danger: info.destructive,
          // A destructive call is never remembered for the chat, so it offers
          // no scope option at all.
          optionLabel: info.destructive ? undefined : 'Allow in this chat',
          optionHelp: info.destructive ? undefined : 'Applies to this conversation only; cleared when you switch chats.'
        });
        if (!result.confirmed) return 'deny';
        return result.option ? 'chat' : 'once';
      },
      openLink: url => openExternalLink(url),
      linkOpened: origin => {
        toasts.info(`Plugin “${name}” opened ${origin}.`);
      },
      sendToChat: requestSendToChat,
      setDisplayMode: mode => {
        displayMode = mode;
        if (mode === 'fullscreen') {
          void tick().then(() => containerElement?.focus());
        } else {
          void tick().then(() => fullscreenButton?.focus());
        }
      },
      setHeight: value => {
        height = value;
      },
      // `ui/request-teardown` is a normal end of life, not an error: the widget
      // keeps its part in the message and offers Reopen.
      onTeardown: () => void close(),
      log: recordLog
    };
  }

  async function setup() {
    const request = ++setupSequence;
    await teardown();
    // A newer setup started while this one waited for the previous close.
    if (request !== setupSequence) return;
    const run = ++lifecycle;
    tornDown = false;
    phase = 'loading';
    failure = '';
    displayMode = 'inline';
    height = DEFAULT_WIDGET_HEIGHT;
    // The sandbox is a separate loopback origin. When the page itself is served
    // from a LAN address the iframe can never be reached and the browser reports
    // an opaque sandbox error, so explain the requirement before any request.
    if (!isLoopbackHost(window.location.hostname)) {
      phase = 'loopback';
      return;
    }
    const controller = new AbortController();
    sessionAbort = controller;

    const current = app.findPlugin(widget.plugin_id);
    if (!current) {
      fallback('This widget belongs to a plugin that is not configured. Add it in Settings to render it again.');
      return;
    }
    if (!current.enabled) {
      fallback(`The plugin “${current.name}” is turned off. Enable it in Settings to render this widget.`);
      return;
    }
    // Warm the annotation/domain lookup so the first consent ask is immediate.
    void loadPluginTools();

    try {
      sdk = await import('@modelcontextprotocol/ext-apps/app-bridge');
    } catch {
      if (run === lifecycle && !controller.signal.aborted) fallback('The plugin host could not be loaded in this browser.');
      return;
    }
    if (run !== lifecycle || controller.signal.aborted) return;

    const session = await acquireSession(current.id, controller);
    if (!session) return;
    if (run !== lifecycle || controller.signal.aborted) {
      // A newer setup or teardown owns the widget now; never leak this token.
      void app.releasePluginUiSession(current.id, session.token);
      return;
    }
    permissions = session.permissions;
    sessionToken = session.token;
    sessionPluginId = current.id;
    const proxyOrigin = sandboxOrigin(session.proxy_url);
    if (!proxyOrigin) {
      fallback('The plugin sandbox address is not a loopback HTTP origin.');
      return;
    }

    let html: string;
    try {
      html = await cachedHtml(current.id, session.resource_id, controller.signal);
    } catch (cause) {
      if (run === lifecycle && !controller.signal.aborted) fallback(message(cause));
      return;
    }
    if (run !== lifecycle || controller.signal.aborted) return;

    // Attach the readiness listener before the proxy document starts loading;
    // its one-shot ready notification is otherwise easy to miss.
    const ready = waitForSandboxProxyReady({
      target: window,
      proxyWindow: () => iframeElement?.contentWindow ?? null,
      origin: proxyOrigin
    });
    iframeSrc = session.proxy_url;
    await tick();
    if (run !== lifecycle || controller.signal.aborted) return;
    const frameWindow = iframeElement?.contentWindow;
    if (!frameWindow) {
      fallback('The plugin sandbox could not be embedded.');
      return;
    }

    const appBridge = new sdk.AppBridge(
      null,
      { name: 'EggUI', version: hostVersion },
      { openLinks: {}, serverTools: {}, logging: {} },
      { hostContext: hostContext() }
    );
    bridge = appBridge as unknown as WidgetBridge;
    const bridgeTransport = new sdk.PostMessageTransport(frameWindow, frameWindow);
    transport = bridgeTransport;
    const handlers = installWidgetBridgeHandlers(bridge, widgetDeps(current.name));
    // The base style is issued once, with the theme active at mount time. A
    // later theme change only sends `hostContext.theme`; recreating the
    // document would discard widget state.
    const sandboxAppearance = sandboxTheme(theme.mode);

    try {
      await startWidgetBridge({
        bridge,
        transport: bridgeTransport,
        proxyWindow: frameWindow,
        html,
        csp: session.csp,
        permissions: permissionsToObject(session.permissions),
        theme: sandboxAppearance.theme,
        colors: sandboxAppearance.colors,
        initialized: handlers.initialized,
        ready
      });
      if (run !== lifecycle || controller.signal.aborted) return;
      await handlers.sendToolData();
    } catch (cause) {
      if (run === lifecycle && !controller.signal.aborted) fallback(message(cause));
      return;
    }
    if (run !== lifecycle || controller.signal.aborted) return;
    initialized = true;
    phase = 'ready';
  }

  async function teardown(): Promise<number> {
    const token = ++lifecycle;
    if (tornDown) return token;
    tornDown = true;
    initialized = false;
    displayMode = 'inline';
    restoreFullscreenBackground();
    pendingResolve?.(false);
    pendingResolve = null;
    sendOpen = false;
    pendingText = '';
    sessionAbort?.abort();
    sessionAbort = null;
    const releasedToken = sessionToken;
    const pluginId = sessionPluginId;
    sessionToken = '';
    sessionPluginId = '';
    if (releasedToken && pluginId) void app.releasePluginUiSession(pluginId, releasedToken);
    if (resizeFrame) {
      cancelAnimationFrame(resizeFrame);
      resizeFrame = 0;
    }
    if (bridge) {
      try {
        void Promise.resolve(bridge.teardownResource({})).catch(() => {});
      } catch {
        // The transport may already be closed.
      }
    }
    const closingBridge = bridge;
    const closingTransport = transport;
    bridge = null;
    transport = null;
    // Clear synchronously so a newer session can mount immediately; the
    // bounded close below never touches the next session's iframe.
    iframeSrc = '';
    if (closingTransport) await closeWithin(() => closingTransport.close());
    if (closingBridge) await closeWithin(() => closingBridge.close());
    return token;
  }

  function retry() {
    void setup();
  }

  /**
   * A plugin-requested teardown is a closed state, not a failure. The bridge
   * and iframe are released, no error is recorded, and the message keeps the
   * widget part so Reopen can mount a fresh session without calling the tool.
   */
  async function close() {
    failure = '';
    const token = await teardown();
    if (token === lifecycle) phase = 'closed';
  }

  /**
   * Shared Reopen/Reload path. Both labels mount a fresh sandbox session and
   * re-send the stored tool input/result; neither re-runs the tool, and neither
   * forces a server resource refresh (the shared HTML cache TTL governs it).
   */
  function restart() {
    void setup();
  }

  function toggleFullscreen() {
    if (!initialized) return;
    const next: HostDisplayMode = displayMode === 'fullscreen' ? 'inline' : 'fullscreen';
    displayMode = next;
    if (next === 'fullscreen') {
      void tick().then(() => containerElement?.focus());
    } else {
      void tick().then(() => fullscreenButton?.focus());
    }
    try {
      void bridge?.sendHostContextChange({ displayMode: next });
    } catch {
      // A closed widget cannot observe the change.
    }
  }

  /**
   * Make every region outside the widget's own ancestor chain inert while the
   * overlay is open. `inert` is inherited, so the widget's ancestors (and the
   * widget itself) must stay interactive: only siblings at each level up to
   * `.app-shell` are frozen. The app dialogs live outside `.app-shell`, which
   * keeps a tool-consent dialog usable above the overlay. A missing shell is
   * tolerated; the overlay still covers the app.
   */
  function applyFullscreenBackground() {
    restoreFullscreenBackground();
    const container = containerElement;
    if (!container) return;
    const shell = container.closest('.app-shell');
    const added: HTMLElement[] = [];
    if (shell) {
      let node: HTMLElement | null = container;
      while (node && node !== shell) {
        const parent: HTMLElement | null = node.parentElement;
        if (!parent) break;
        for (const sibling of Array.from(parent.children)) {
          if (!(sibling instanceof HTMLElement) || sibling === node) continue;
          if (sibling.contains(container) || sibling.hasAttribute('inert')) continue;
          sibling.setAttribute('inert', '');
          added.push(sibling);
        }
        node = parent;
      }
    }
    inertedSiblings = added;
    if (bodyOverflowBeforeFullscreen === null) {
      bodyOverflowBeforeFullscreen = document.body.style.overflow;
    }
    document.body.style.overflow = 'hidden';
  }

  /** Restore exactly what the fullscreen entry changed. */
  function restoreFullscreenBackground() {
    for (const element of inertedSiblings) element.removeAttribute('inert');
    inertedSiblings = [];
    if (bodyOverflowBeforeFullscreen !== null) {
      document.body.style.overflow = bodyOverflowBeforeFullscreen;
      bodyOverflowBeforeFullscreen = null;
    }
  }

  function hostChromeFocusables(): HTMLElement[] {
    const container = containerElement;
    if (!container) return [];
    return Array.from(container.querySelectorAll<HTMLElement>(
      'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), iframe, [tabindex]:not([tabindex="-1"])'
    )).filter(element => !element.hasAttribute('inert'));
  }

  function handleKeydown(event: KeyboardEvent) {
    if (displayMode !== 'fullscreen') return;
    if (event.key === 'Escape') {
      event.stopPropagation();
      toggleFullscreen();
      return;
    }
    if (event.key !== 'Tab') return;
    const chrome = hostChromeFocusables();
    if (!chrome.length) {
      event.preventDefault();
      containerElement?.focus();
      return;
    }
    const active = document.activeElement;
    if (event.shiftKey) {
      if (active === chrome[0] || !chrome.includes(active as HTMLElement)) {
        event.preventDefault();
        chrome[chrome.length - 1].focus();
      }
      return;
    }
    if (active === chrome[chrome.length - 1] || !chrome.includes(active as HTMLElement)) {
      event.preventDefault();
      chrome[0].focus();
    }
  }

  onMount(() => {
    void setup();
    let observer: ResizeObserver | null = null;
    if (typeof ResizeObserver === 'function' && containerElement) {
      observer = new ResizeObserver(entries => {
        const width = Math.round(entries[0]?.contentRect.width ?? 0);
        if (!width || width === lastWidth) return;
        lastWidth = width;
        if (resizeFrame) cancelAnimationFrame(resizeFrame);
        resizeFrame = requestAnimationFrame(() => {
          if (!initialized) return;
          try {
            void bridge?.sendHostContextChange({ containerDimensions: { width, maxHeight: MAX_WIDGET_HEIGHT } });
          } catch {
            // The bridge is closed during teardown.
          }
        });
      });
      observer.observe(containerElement);
    }
    return () => {
      observer?.disconnect();
      void teardown();
    };
  });

  $effect(() => {
    if (displayMode !== 'fullscreen') return;
    applyFullscreenBackground();
    // The widget iframe is cross-origin: a key pressed inside it never reaches
    // this document, so this window listener only covers host focus. The
    // visible minimize control is the second exit.
    const onEscape = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return;
      event.preventDefault();
      toggleFullscreen();
    };
    window.addEventListener('keydown', onEscape, true);
    return () => {
      window.removeEventListener('keydown', onEscape, true);
      restoreFullscreenBackground();
    };
  });

  $effect(() => {
    const mode = theme.mode;
    if (!initialized) return;
    try {
      void bridge?.sendHostContextChange({ theme: hostTheme(mode) });
    } catch {
      // A closed widget cannot observe the change.
    }
  });

  $effect(() => {
    const value = height;
    containerElement?.style.setProperty('--plugin-widget-height', `${value}px`);
  });
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<div
  class="plugin-widget"
  class:plugin-widget--fullscreen={displayMode === 'fullscreen'}
  class:plugin-widget--loading={phase === 'loading'}
  class:plugin-widget--flush={widget.ui_meta.prefers_border === false}
  bind:this={containerElement}
  role={displayMode === 'fullscreen' ? 'dialog' : 'group'}
  aria-modal={displayMode === 'fullscreen' ? 'true' : undefined}
  aria-labelledby={displayMode === 'fullscreen' ? widgetNameId : undefined}
  aria-busy={phase === 'loading'}
  tabindex={displayMode === 'fullscreen' ? -1 : undefined}
  onkeydown={handleKeydown}
>
  <div class="plugin-widget-head">
    <div class="plugin-widget-head-copy">
      <span class="plugin-widget-name" id={widgetNameId} dir="auto">Widget by {pluginName}</span>
      {#if displayDomain}
        <span class="plugin-widget-domain" dir="ltr">{displayDomain}</span>
      {/if}
    </div>
    <div class="plugin-widget-actions">
      {#if phase === 'ready' || phase === 'fallback'}
        <button
          class="btn btn--ghost btn--icon btn--sm"
          type="button"
          aria-label="Reload widget"
          title="Reload"
          onclick={restart}
        >
          <RotateCw class="icon-sm" aria-hidden="true" />
        </button>
      {/if}
      {#if phase === 'ready'}
        <button
          class="btn btn--ghost btn--icon btn--sm"
          type="button"
          bind:this={fullscreenButton}
          aria-label={displayMode === 'fullscreen' ? 'Exit fullscreen widget' : 'View widget fullscreen'}
          title={displayMode === 'fullscreen' ? 'Exit fullscreen' : 'Fullscreen'}
          onclick={toggleFullscreen}
        >
          {#if displayMode === 'fullscreen'}
            <Minimize2 class="icon-sm" aria-hidden="true" />
          {:else}
            <Maximize2 class="icon-sm" aria-hidden="true" />
          {/if}
        </button>
      {/if}
    </div>
  </div>

  {#if iframeSrc}
    <iframe
      bind:this={iframeElement}
      class="plugin-widget-frame"
      src={iframeSrc}
      sandbox={WIDGET_PROXY_SANDBOX}
      title={frameTitle}
      allow={allowAttribute || undefined}
      referrerpolicy="no-referrer"
    ></iframe>
  {/if}

  {#if phase === 'loading' && !iframeSrc}
    <div class="plugin-widget-skeleton" aria-hidden="true">
      <div class="skeleton skeleton-block"></div>
      <p class="hint">Loading plugin widget…</p>
    </div>
  {:else if phase === 'loading'}
    <p class="plugin-widget-status" role="status">Starting plugin widget…</p>
  {:else if phase === 'busy'}
    <div class="plugin-widget-busy" role="status">
      <p class="plugin-widget-status">{BUSY_MESSAGE}</p>
      <Button variant="secondary" size="sm" onclick={retry}>Retry</Button>
    </div>
  {:else if phase === 'loopback'}
    <PluginWidgetFallback
      pluginName={pluginName}
      message={LOOPBACK_MESSAGE}
      contentText={widget.content_text}
      structuredContent={widget.structured_content}
      logEntries={logEntries}
    />
  {:else if phase === 'fallback'}
    <PluginWidgetFallback
      pluginName={pluginName}
      message={failure}
      contentText={widget.content_text}
      structuredContent={widget.structured_content}
      logEntries={logEntries}
      onretry={retry}
    />
  {:else if phase === 'closed'}
    <section class="plugin-widget-closed" aria-label="Plugin widget closed">
      <p class="plugin-widget-closed-head" role="status">
        <span class="plugin-widget-closed-title">Widget closed</span>
        <span class="plugin-widget-closed-plugin">Widget by {pluginName}</span>
      </p>
      {#if widget.content_text}
        <p class="plugin-widget-fallback-text" dir="auto">{widget.content_text}</p>
      {/if}
      {#if closedTable}
        <div class="plugin-widget-fallback-table">
          <table>
            <thead>
              <tr>
                {#each closedTable.columns as column (column)}
                  <th scope="col">{column}</th>
                {/each}
              </tr>
            </thead>
            <tbody>
              {#each closedTable.rows as row, index (index)}
                <tr>
                  {#each row as cell, cellIndex (cellIndex)}
                    <td>{cell}</td>
                  {/each}
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {/if}
      <WidgetLogDetails entries={logEntries} />
      <div class="plugin-widget-closed-actions">
        <span class="hint">Reopening does not run the tool again.</span>
        <Button variant="secondary" size="sm" onclick={restart}>
          <RotateCw class="icon-sm" aria-hidden="true" /> Reopen
        </Button>
      </div>
    </section>
  {/if}

  {#if sendOpen}
    <div class="plugin-widget-send" role="group" aria-label="Send a widget message to the chat">
      <label class="plugin-widget-send-label" for="plugin-widget-message-{messageId}-{widget.widget_id}">
        Message from {pluginName} (editable)
      </label>
      <textarea
        id="plugin-widget-message-{messageId}-{widget.widget_id}"
        class="textarea"
        rows="3"
        maxlength="8000"
        bind:value={pendingText}
      ></textarea>
      <div class="inline-actions">
        <Button variant="primary" size="sm" onclick={() => void confirmSendToChat()}>Send to chat</Button>
        <Button variant="ghost" size="sm" onclick={dismissSendToChat}>Dismiss</Button>
        <span class="hint">Nothing is sent until you confirm.</span>
      </div>
    </div>
  {/if}
</div>
