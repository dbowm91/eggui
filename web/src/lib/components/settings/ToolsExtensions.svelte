<script lang="ts">
  import { app } from '../../app-state.svelte';
  import { McpServersState, mcpServersState } from '../../mcp-state.svelte';
  import { ToolsState, toolsState } from '../../tools-state.svelte';
  import BrowserSettings from './BrowserSettings.svelte';
  import McpServersSection from './McpServersSection.svelte';
  import PluginSettings from './PluginSettings.svelte';

  // Chat M016: the Tools & extensions tab's three extension blocks, deferred
  // behind one list. The children move here whole: their internals, their
  // props and their test ids are untouched.
  let {
    store = toolsState,
    mcpStore = mcpServersState
  }: { store?: ToolsState; mcpStore?: McpServersState } = $props();

  type ExtensionId = 'browser' | 'plugins' | 'mcp';

  let selected = $state<ExtensionId | null>(null);

  /** One interaction opens a block; the same control closes it again. */
  function select(id: ExtensionId) {
    selected = selected === id ? null : id;
  }

  // The summaries are derived from state that is already loaded: the browser
  // and plugin settings come with the app's own payload, the MCP server list
  // from the manager's own onMount. No block is fetched twice.
  const browserSummary = $derived.by(() => {
    const installed = app.browserInstalled ?? 'no browser found';
    const state = app.browserEnabled ? 'on' : 'off';
    const hosts = app.browserAllowedHosts.length;
    return installed + ' · browser tools ' + state + ' · ' + hosts + ' allowed hosts';
  });

  const pluginsSummary = $derived.by(() => {
    if (app.pluginsError) return 'unavailable';
    if (!app.pluginsLoaded) return 'loading';
    if (!app.plugins.length) return 'no plugins configured';
    const enabled = app.plugins.filter(plugin => plugin.enabled).length;
    return app.plugins.length + ' configured · ' + enabled + ' enabled';
  });

  const mcpSummary = $derived.by(() => {
    // The tool list says whether this build carries MCP at all, so the
    // summary waits for it before it claims anything.
    if (store.error) return 'unavailable';
    if (!store.loaded) return 'loading';
    if (!store.mcpAvailable) return 'not available in this build';
    if (!mcpStore.loaded) return 'loading';
    if (!mcpStore.servers.length) return 'no servers configured';
    return mcpStore.servers.length + ' configured';
  });
</script>

<div class="tools-extensions">
  <ul class="tools-extensions-list" aria-label="Extensions">
    <li>
      <button
        type="button"
        class="btn btn--secondary tools-extension-button"
        data-extension="browser"
        aria-expanded={selected === 'browser'}
        aria-controls="tools-extension-browser"
        onclick={() => select('browser')}
      >
        <span class="tools-extension-name">Browser settings</span>
        <span class="tools-extension-summary">{browserSummary}</span>
      </button>
    </li>
    <li>
      <button
        type="button"
        class="btn btn--secondary tools-extension-button"
        data-extension="plugins"
        aria-expanded={selected === 'plugins'}
        aria-controls="tools-extension-plugins"
        onclick={() => select('plugins')}
      >
        <span class="tools-extension-name">Plugins settings</span>
        <span class="tools-extension-summary">{pluginsSummary}</span>
      </button>
    </li>
    <li>
      <button
        type="button"
        class="btn btn--secondary tools-extension-button"
        data-extension="mcp"
        aria-expanded={selected === 'mcp'}
        aria-controls="tools-extension-mcp"
        onclick={() => select('mcp')}
      >
        <span class="tools-extension-name">MCP servers</span>
        <span class="tools-extension-summary">{mcpSummary}</span>
      </button>
    </li>
  </ul>

  <!-- The browser and plugins cards move here from the settings page, and the
       MCP server manager moves here from the tool catalog. Their headings
       and their regions keep their names. -->
  <section
    class="card settings-section tools-extension"
    id="tools-extension-browser"
    aria-labelledby="browser-title"
    hidden={selected !== 'browser'}
  >
    <h2 tabindex="-1" id="browser-title">Browser</h2>
    <p>
      An accessibility-first browser for pages that need JavaScript, a click or a login. It is ordinary-chat only
      and never a deep-research, scheduled or bot tool.
    </p>
    <BrowserSettings />
  </section>

  <section
    class="card settings-section tools-extension"
    id="tools-extension-plugins"
    aria-labelledby="plugins-title"
    hidden={selected !== 'plugins'}
  >
    <h2 tabindex="-1" id="plugins-title">Plugins</h2>
    <p>Loopback MCP Apps servers can offer tools and sandboxed widgets inside chats. Plugins are opt-in per conversation.</p>
    <PluginSettings />
  </section>

  <section
    class="card settings-section tools-extension"
    id="tools-extension-mcp"
    aria-labelledby="tools-mcp-title"
    hidden={selected !== 'mcp'}
  >
    <h2 tabindex="-1" id="tools-mcp-title">MCP servers</h2>
    {#if store.mcpAvailable}
      <!-- Integration M015: the section is self-contained. The catalog toggle
           can only hide an approved server's tools; it can never expose an
           unapproved one. -->
      <McpServersSection store={mcpStore} />
    {:else}
      <p class="hint">
        MCP servers are not available in this build. The catalog toggle can only hide an approved server's tools; it
        can never expose an unapproved one.
      </p>
    {/if}
  </section>
</div>

<style>
  .tools-extensions {
    display: grid;
    gap: 12px;
    min-width: 0;
  }

  .tools-extensions-list {
    display: grid;
    gap: 6px;
    margin: 0;
    padding: 12px 14px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--surface-raised);
    list-style: none;
  }

  .tools-extension-button {
    width: 100%;
    min-height: 34px;
    padding: 6px 12px;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
    font-weight: 600;
  }

  .tools-extension-button[aria-expanded='true'] {
    border-color: color-mix(in srgb, var(--accent) 36%, var(--border));
    background: var(--accent-weak);
    color: var(--accent-text);
  }

  .tools-extension-name {
    text-align: left;
  }

  .tools-extension-summary {
    color: var(--muted);
    font-size: var(--fs-md);
    font-weight: 500;
    text-align: right;
  }

  .tools-extension-button[aria-expanded='true'] .tools-extension-summary {
    color: inherit;
  }

  .tools-extension[hidden] {
    display: none;
  }
</style>
