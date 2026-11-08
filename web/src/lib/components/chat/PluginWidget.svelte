<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { Maximize2, Minimize2 } from '@lucide/svelte';
  import type { PluginCallResult, PluginUiSession, WidgetPart } from '../../api';
  import { app } from '../../app-state.svelte';
  import { confirmDialog } from '../../confirm.svelte';
  import {
    installWidgetBridgeHandlers,
    hostTheme,
    sandboxOrigin,
    startWidgetBridge,
    waitForSandboxProxyReady,
    WIDGET_PROXY_SANDBOX,
    type HostDisplayMode,
    type WidgetBridge,
    type WidgetBridgeDeps
  } from '../../plugin-bridge';
  import {
    DEFAULT_WIDGET_HEIGHT,
    MAX_WIDGET_HEIGHT,
    permissionsToObject,
    pluginLabel
  } from '../../plugins';
  import { theme } from '../../theme.svelte';
  import Button from '../ui/Button.svelte';
  import PluginWidgetFallback from './PluginWidgetFallback.svelte';

  let { widget, messageId = '', live = false }: { widget: WidgetPart; messageId?: string; live?: boolean } = $props();

  const hostVersion = '0.1.0';
  const htmlCache = new Map<string, string>();

  const plugin = $derived(app.findPlugin(widget.plugin_id));
  const pluginName = $derived(pluginLabel(plugin, widget.plugin_id));
  const frameTitle = $derived(`Plugin widget: ${pluginName}`);

  let phase = $state<'loading' | 'ready' | 'fallback'>('loading');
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

  let iframeElement = $state<HTMLIFrameElement | undefined>();
  let containerElement = $state<HTMLDivElement | undefined>();
  let fullscreenButton = $state<HTMLButtonElement | undefined>();
  let bridge: WidgetBridge | null = null;
  let transport: { close: () => Promise<void> } | null = null;
  let initialized = false;
  let tornDown = false;
  let pendingResolve: ((value: boolean) => void) | null = null;
  let sessionAbort: AbortController | null = null;
  let lastWidth = 0;
  let resizeFrame = 0;

  function message(cause: unknown): string {
    if (cause instanceof Error && cause.message) return Array.from(cause.message).slice(0, 300).join('');
    return 'The plugin widget could not be loaded.';
  }

  function fallback(reason: string) {
    failure = reason;
    phase = 'fallback';
    void teardown();
  }

  async function cachedHtml(pluginId: string, resourceId: string, signal: AbortSignal): Promise<string> {
    const key = `${pluginId}:${resourceId}`;
    const cached = htmlCache.get(key);
    if (cached) return cached;
    const html = await app.pluginWidgetHtml(pluginId, resourceId, signal);
    if (htmlCache.size > 32) htmlCache.clear();
    htmlCache.set(key, html);
    return html;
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
      input: widget.input,
      toolResult: toolResult(),
      callTool: (tool, args) => app.callPluginWidgetTool(widget.plugin_id, tool, args),
      confirmCall: async info => confirmDialog.ask({
        title: info.destructive ? 'Allow a consequential plugin tool call?' : 'Allow plugin tool call?',
        message: `The “${name}” widget wants to call “${info.tool}”.\n\nArguments:\n${info.preview}`,
        confirmLabel: 'Allow call',
        cancelLabel: 'Deny',
        danger: info.destructive
      }),
      openLink: url => {
        window.open(url, '_blank', 'noopener,noreferrer');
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
      onTeardown: () => fallback('The plugin closed this widget.'),
      log: entry => console.debug('[plugin widget]', entry)
    };
  }

  async function setup() {
    await teardown();
    tornDown = false;
    phase = 'loading';
    failure = '';
    displayMode = 'inline';
    height = DEFAULT_WIDGET_HEIGHT;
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

    try {
      sdk = await import('@modelcontextprotocol/ext-apps/app-bridge');
    } catch {
      fallback('The plugin host could not be loaded in this browser.');
      return;
    }

    let session: PluginUiSession;
    try {
      session = await app.pluginWidgetSession(current.id, widget.resource_uri);
    } catch (cause) {
      if (!controller.signal.aborted) fallback(`${message(cause)} Reconnect the plugin in Settings, then retry.`);
      return;
    }
    if (controller.signal.aborted) return;
    const proxyOrigin = sandboxOrigin(session.proxy_url);
    if (!proxyOrigin) {
      fallback('The plugin sandbox address is not a loopback HTTP origin.');
      return;
    }
    permissions = session.permissions;
    sessionToken = session.token;
    sessionPluginId = current.id;

    let html: string;
    try {
      html = await cachedHtml(current.id, session.resource_id, controller.signal);
    } catch (cause) {
      if (!controller.signal.aborted) fallback(message(cause));
      return;
    }
    if (controller.signal.aborted) return;

    // Attach the readiness listener before the proxy document starts loading;
    // its one-shot ready notification is otherwise easy to miss.
    const ready = waitForSandboxProxyReady({
      target: window,
      proxyWindow: () => iframeElement?.contentWindow ?? null,
      origin: proxyOrigin
    });
    iframeSrc = session.proxy_url;
    await tick();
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

    try {
      await startWidgetBridge({
        bridge,
        transport: bridgeTransport,
        proxyWindow: frameWindow,
        html,
        csp: session.csp,
        permissions: permissionsToObject(session.permissions),
        initialized: handlers.initialized,
        ready
      });
      await handlers.sendToolData();
    } catch (cause) {
      if (!controller.signal.aborted) fallback(message(cause));
      return;
    }
    if (controller.signal.aborted) return;
    initialized = true;
    phase = 'ready';
  }

  async function teardown() {
    if (tornDown) return;
    tornDown = true;
    initialized = false;
    pendingResolve?.(false);
    pendingResolve = null;
    sessionAbort?.abort();
    sessionAbort = null;
    const token = sessionToken;
    const pluginId = sessionPluginId;
    sessionToken = '';
    sessionPluginId = '';
    if (token && pluginId) void app.releasePluginUiSession(pluginId, token);
    if (resizeFrame) cancelAnimationFrame(resizeFrame);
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
    if (closingTransport) await closingTransport.close().catch(() => {});
    if (closingBridge) await closingBridge.close().catch(() => {});
    iframeSrc = '';
  }

  function retry() {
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

  function handleKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape' && displayMode === 'fullscreen') {
      event.stopPropagation();
      toggleFullscreen();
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
  bind:this={containerElement}
  role={displayMode === 'fullscreen' ? 'dialog' : 'group'}
  aria-modal={displayMode === 'fullscreen' ? 'true' : undefined}
  aria-label={displayMode === 'fullscreen' ? frameTitle : undefined}
  aria-busy={phase === 'loading'}
  tabindex={displayMode === 'fullscreen' ? -1 : undefined}
  onkeydown={handleKeydown}
>
  <div class="plugin-widget-head">
    <div class="plugin-widget-head-copy">
      <span class="plugin-widget-kicker">Plugin widget</span>
      <span class="plugin-widget-name" dir="auto">Widget by {pluginName}</span>
      {#if live}<span class="badge badge--accent">Live</span>{/if}
    </div>
    <div class="plugin-widget-actions">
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
  {:else if phase === 'fallback'}
    <PluginWidgetFallback
      pluginName={pluginName}
      message={failure}
      contentText={widget.content_text}
      structuredContent={widget.structured_content}
      onretry={retry}
    />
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
