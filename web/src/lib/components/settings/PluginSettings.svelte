<script lang="ts">
  import { Plug, RefreshCw, ShieldAlert, Trash2 } from '@lucide/svelte';
  import { app } from '../../app-state.svelte';
  import { confirmDialog } from '../../confirm.svelte';
  import {
    derivePluginId,
    pluginDomains,
    pluginDomainsSummary,
    validPluginId
  } from '../../plugins';
  import type { PluginSummary, PluginTool } from '../../api';
  import Button from '../ui/Button.svelte';

  let name = $state('');
  let url = $state('http://127.0.0.1:8765/mcp');
  let id = $state('');
  let idEdited = $state(false);
  let formError = $state('');
  let toolsByPlugin = $state<Record<string, PluginTool[]>>({});
  let detailsLoaded = $state<string[]>([]);

  const plugins = $derived(app.plugins);
  // One plugin action at a time: every row control and the add form lock
  // while any action is in flight, not only the row that started it.
  const busy = $derived(app.pluginBusyId !== '' || app.pluginAddBusy);

  function updateIdFromName(value: string) {
    name = value;
    if (!idEdited) id = derivePluginId(value);
  }

  function toolsFor(plugin: PluginSummary): PluginTool[] {
    return toolsByPlugin[plugin.id] ?? [];
  }

  async function loadTools(plugin: PluginSummary) {
    if (detailsLoaded.includes(plugin.id)) return;
    detailsLoaded = [...detailsLoaded, plugin.id];
    const result = await app.pluginTools(plugin.id);
    if (result) toolsByPlugin = { ...toolsByPlugin, [plugin.id]: result.tools };
  }

  $effect(() => {
    for (const plugin of plugins) {
      if (plugin.enabled && plugin.connected && !detailsLoaded.includes(plugin.id)) {
        void loadTools(plugin);
      }
    }
  });

  async function addPlugin(event: SubmitEvent) {
    event.preventDefault();
    formError = '';
    const trimmedName = name.trim();
    const trimmedUrl = url.trim();
    const pluginId = id.trim();
    if (!trimmedName || trimmedName.length > 80) {
      formError = 'A plugin name of 1–80 characters is required.';
      return;
    }
    if (!/^http:\/\/(127\.0\.0\.1|localhost|\[::1\])(:\d{1,5})(\/[^\s?#]*)?$/.test(trimmedUrl)) {
      formError = 'Use a loopback http URL with an explicit port, for example http://127.0.0.1:8765/mcp.';
      return;
    }
    if (!validPluginId(pluginId)) {
      formError = 'The id must use lowercase letters, digits, hyphens, or underscores (1–64 characters).';
      return;
    }
    if (plugins.some(plugin => plugin.id === pluginId)) {
      formError = 'That plugin id is already configured.';
      return;
    }
    const confirmed = await confirmDialog.ask({
      title: 'Add MCP Apps plugin?',
      message: `Name: ${trimmedName}\nURL: ${trimmedUrl}\nId: ${pluginId}\n\nEggUI will contact this loopback server to discover its tools and resources. Plugin code runs in a sandbox: it cannot read the EggUI page and can only reach the network domains it declares. Nothing is sent anywhere until you use the plugin.`,
      confirmLabel: 'Add plugin',
      cancelLabel: 'Cancel'
    });
    if (!confirmed) return;
    const created = await app.addPlugin({ id: pluginId, name: trimmedName, url: trimmedUrl, enabled: true });
    if (!created) return;
    name = '';
    url = 'http://127.0.0.1:8765/mcp';
    id = '';
    idEdited = false;
    await reviewAdded(created);
  }

  async function reviewAdded(plugin: PluginSummary) {
    let tools: PluginTool[] = [];
    if (plugin.enabled) {
      const result = await app.pluginTools(plugin.id);
      if (result) {
        tools = result.tools;
        detailsLoaded = [...detailsLoaded, plugin.id];
        toolsByPlugin = { ...toolsByPlugin, [plugin.id]: tools };
      }
    }
    const domains = pluginDomains(tools);
    const description = [
      `Name: ${plugin.name}`,
      `URL: ${plugin.url}`,
      `Tools found: ${plugin.connected ? tools.length || plugin.tool_count : 0}`,
      `Declared network domains: ${pluginDomainsSummary(domains)}`,
      '',
      'Plugin code runs in a sandbox on a separate loopback origin. Enable it for this workspace?'
    ].join('\n');
    const keep = await confirmDialog.ask({
      title: plugin.connected ? 'Plugin connected' : 'Plugin configured, not connected',
      message: description,
      confirmLabel: 'Enable plugin',
      cancelLabel: 'Keep disabled',
      danger: false
    });
    if (!keep) await app.updatePlugin(plugin.id, { enabled: false });
  }

  async function toggleEnabled(plugin: PluginSummary, checked: boolean) {
    if (checked) {
      const tools = toolsFor(plugin);
      const domains = pluginDomains(tools);
      const confirmed = await confirmDialog.ask({
        title: 'Enable this plugin?',
        message: `Name: ${plugin.name}\nURL: ${plugin.url}\nTools: ${plugin.connected ? plugin.tool_count : 'discovered on enable'}\nDeclared network domains: ${domains.length ? pluginDomainsSummary(domains) : 'discovered on enable'}\n\nPlugin code runs in a sandbox. Enable it for this workspace?`,
        confirmLabel: 'Enable plugin'
      });
      if (!confirmed) return;
    }
    await app.updatePlugin(plugin.id, { enabled: checked });
  }

  async function testPlugin(plugin: PluginSummary) {
    const summary = await app.testPlugin(plugin.id);
    if (summary) {
      detailsLoaded = detailsLoaded.filter(item => item !== plugin.id);
      const result = await app.pluginTools(plugin.id);
      if (result) {
        detailsLoaded = [...detailsLoaded, plugin.id];
        toolsByPlugin = { ...toolsByPlugin, [plugin.id]: result.tools };
      }
    }
  }

  async function removePlugin(plugin: PluginSummary) {
    const confirmed = await confirmDialog.ask({
      title: 'Remove this plugin?',
      message: `Remove “${plugin.name}” from this workspace?\n\nExisting messages stay readable; their widgets will show the recorded result as a plain fallback instead. No conversation or tool result is deleted.`,
      confirmLabel: 'Remove plugin',
      danger: true
    });
    if (!confirmed) return;
    await app.removePlugin(plugin.id);
    detailsLoaded = detailsLoaded.filter(item => item !== plugin.id);
  }

  function statusLabel(plugin: PluginSummary): string {
    if (!plugin.enabled) return 'Disabled';
    if (plugin.connected) return `${plugin.tool_count} tool${plugin.tool_count === 1 ? '' : 's'}`;
    if (plugin.last_error_class) return `Not connected · ${plugin.last_error_class}`;
    return 'Not connected';
  }
</script>

<div class="plugin-settings">
  <p class="hint">
    MCP Apps plugins run on loopback only. Their HTML runs in a sandboxed iframe on a separate origin;
    it never enters the EggUI page and cannot read this workspace.
  </p>

  {#if app.pluginsError}
    <p class="alert alert--error" role="alert">{app.pluginsError}</p>
  {/if}

  {#if app.pluginsLoading && !app.pluginsLoaded}
    <p class="hint" role="status">Loading plugins…</p>
  {:else if !plugins.length}
    <div class="empty-state">
      <p>No plugins configured. Add a loopback MCP Apps server to offer its tools and widgets in chats.</p>
    </div>
  {:else}
    <ul class="plugin-list" aria-label="Configured plugins">
      {#each plugins as plugin (plugin.id)}
        <li class="plugin-row">
          <div class="plugin-row-main">
            <div class="plugin-row-head">
              <Plug class="icon-sm" aria-hidden="true" />
              <h3 dir="auto">{plugin.name}</h3>
              <span class="badge" class:badge--warning={!plugin.enabled}>{plugin.enabled ? 'Enabled' : 'Disabled'}</span>
              <span class="badge" class:badge--accent={plugin.connected} class:badge--warning={plugin.enabled && !plugin.connected}>
                {statusLabel(plugin)}
              </span>
            </div>
            <p class="hint plugin-row-identity">
              <code>{plugin.id}</code>
              <span aria-hidden="true">·</span>
              <code>{plugin.url}</code>
            </p>
            <p class="hint">
              {#if toolsFor(plugin).length}
                Network: {pluginDomainsSummary(pluginDomains(toolsFor(plugin)))}
              {:else if plugin.last_error_class}
                Last error: {plugin.last_error_class}. Existing chat still works.
              {:else}
                Connection tools and network domains appear after discovery.
              {/if}
            </p>
            {#if toolsFor(plugin).length}
              <details class="plugin-tools">
                <summary>Discovered tools ({toolsFor(plugin).length})</summary>
                <ul>
                  {#each toolsFor(plugin) as tool (tool.name)}
                    <li>
                      <code>{tool.namespaced_name}</code>
                      <span class="hint">{tool.visibility.includes('app') ? 'widget + model' : 'model'}</span>
                      {#if tool.description}<span class="plugin-tool-description">{tool.description}</span>{/if}
                    </li>
                  {/each}
                </ul>
              </details>
            {/if}
          </div>
          <div class="plugin-row-actions">
            <Button
              variant="ghost"
              size="sm"
              disabled={!plugin.enabled || busy}
              onclick={() => void testPlugin(plugin)}
            >
              <RefreshCw class="icon-sm" aria-hidden="true" />
              {app.pluginBusyId === plugin.id ? 'Testing…' : 'Test'}
            </Button>
            <label class="check-row plugin-enable">
              <input
                type="checkbox"
                aria-label="Enable {plugin.name}"
                checked={plugin.enabled}
                disabled={busy}
                onchange={(event) => void toggleEnabled(plugin, (event.currentTarget as HTMLInputElement).checked)}
              />
              <span>Enabled</span>
            </label>
            <Button
              variant="ghost"
              size="sm"
              disabled={busy}
              onclick={() => void removePlugin(plugin)}
            >
              <Trash2 class="icon-sm" aria-hidden="true" /> Remove
            </Button>
          </div>
        </li>
      {/each}
    </ul>
  {/if}

  <form class="settings-subsection plugin-add" onsubmit={(event) => void addPlugin(event)} aria-labelledby="plugin-add-title">
    <h3 id="plugin-add-title">Add plugin</h3>
    <label class="field">
      <span>Name</span>
      <input
        class="input"
        maxlength="80"
        autocomplete="off"
        value={name}
        oninput={(event) => updateIdFromName((event.currentTarget as HTMLInputElement).value)}
        placeholder="Local weather"
      />
    </label>
    <label class="field">
      <span>Loopback MCP URL</span>
      <input
        class="input"
        maxlength="2048"
        autocomplete="off"
        spellcheck="false"
        bind:value={url}
        placeholder="http://127.0.0.1:8765/mcp"
      />
    </label>
    <label class="field">
      <span>Plugin id</span>
      <input
        class="input"
        maxlength="64"
        autocomplete="off"
        spellcheck="false"
        value={id}
        oninput={(event) => {
          idEdited = true;
          id = (event.currentTarget as HTMLInputElement).value;
        }}
        placeholder="local-weather"
      />
    </label>
    <p class="hint">
      <ShieldAlert class="icon-sm" aria-hidden="true" />
      Plugin code runs in a sandbox. Only loopback HTTP URLs are accepted; credentials are not supported.
    </p>
    {#if formError}<p class="alert alert--error" role="alert">{formError}</p>{/if}
    <div class="inline-actions">
      <Button variant="primary" type="submit" disabled={busy || !app.online}>
        {app.pluginAddBusy ? 'Adding…' : 'Add plugin'}
      </Button>
      <span class="hint">Up to 8 plugins.</span>
    </div>
  </form>
</div>
