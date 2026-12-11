<script lang="ts">
  import { onMount } from 'svelte';
  import { Plus, RefreshCw, Server, ShieldCheck, Trash2 } from '@lucide/svelte';
  import Button from '../ui/Button.svelte';
  import { McpServersState, mcpServersState } from '../../mcp-state.svelte';
  import {
    approvedCount,
    displayTarget,
    draftFromServer,
    draftToInput,
    draftToPatch,
    emptyDraft,
    reviewDescription,
    statusLabel,
    statusTone,
    toolStateLabel,
    toolStateTone,
    type ServerDraft
  } from '../../mcp-settings';
  import type { McpReviewTool, McpServerSummary } from '../../api';

  let { store = mcpServersState }: { store?: McpServersState } = $props();

  let formOpen = $state(false);
  let editingId = $state('');
  let draft = $state<ServerDraft>(emptyDraft());
  let formErrors = $state<string[]>([]);
  let confirmDelete = $state('');
  let showSecrets = $state(false);

  onMount(() => {
    void store.load();
    const refresh = () => void store.load();
    window.addEventListener('focus', refresh);
    return () => window.removeEventListener('focus', refresh);
  });

  function startAdd() {
    draft = emptyDraft();
    editingId = '';
    formErrors = [];
    formOpen = true;
  }

  function startEdit(server: McpServerSummary) {
    draft = draftFromServer(server);
    editingId = server.id;
    formErrors = [];
    formOpen = true;
    showSecrets = false;
  }

  function closeForm() {
    formOpen = false;
    editingId = '';
    formErrors = [];
    draft = emptyDraft();
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    formErrors = [];
    if (editingId) {
      const result = draftToPatch(draft);
      if (!result.ok) {
        formErrors = result.errors;
        return;
      }
      if (await store.update(editingId, result.patch)) closeForm();
      return;
    }
    const result = draftToInput(draft);
    if (!result.ok) {
      formErrors = result.errors;
      return;
    }
    if (await store.add(result.input)) {
      const id = result.input.id;
      closeForm();
      // First sight: connect and list so the owner can approve each tool.
      void store.review(id);
    }
  }

  async function remove(server: McpServerSummary) {
    if (confirmDelete !== server.id) {
      confirmDelete = server.id;
      return;
    }
    confirmDelete = '';
    await store.remove(server.id);
  }

  function toggleSecrets() {
    showSecrets = !showSecrets;
  }
</script>

<div class="mcp-settings" data-mcp-servers>
  <div class="mcp-head">
    <div>
      <h3>MCP server manager</h3>
      <p>
        Servers you add here can offer tools to ordinary chats. Every tool is quarantined
        until you review its exact description and schema; a changed description or schema
        is quarantined again. A stdio server runs as you on this machine, so approval is
        consent, not a sandbox.
      </p>
    </div>
    <div class="mcp-head-actions">
      <Button variant="secondary" size="sm" onclick={startAdd} disabled={store.busy !== ''}>
        <Plus class="icon-sm" aria-hidden="true" /> New server
      </Button>
      <Button
        variant="ghost"
        size="sm"
        onclick={() => void store.load()}
        disabled={store.loading || store.busy !== ''}
      >
        <RefreshCw class="icon-sm" aria-hidden="true" /> Refresh
      </Button>
    </div>
  </div>

  <label class="check-row mcp-kill-switch">
    <input
      type="checkbox"
      checked={store.enabled}
      disabled={store.busy !== ''}
      onchange={(event) => void store.setKillSwitch((event.currentTarget as HTMLInputElement).checked)}
      data-testid="mcp-kill-switch"
    />
    <span>MCP tools are {store.enabled ? 'on' : 'off'}</span>
  </label>
  <p class="hint">
    Turning this off stops every running MCP server process immediately and withdraws every
    MCP tool from new runs. Approvals are kept.
  </p>

  {#if store.error}
    <p class="alert alert--error" role="alert">{store.error}</p>
  {/if}
  {#if store.reviewError}
    <p class="alert alert--error" role="alert">{store.reviewError}</p>
  {/if}

  {#if !store.available}
    <p class="hint">MCP servers are not available in this build.</p>
  {:else if store.loading && !store.loaded}
    <p class="hint">Loading MCP servers…</p>
  {:else if store.servers.length === 0}
    <p class="hint mcp-empty" data-testid="mcp-empty">
      No MCP servers yet. Add the command of a local server or an HTTPS endpoint.
    </p>
  {:else}
    <ul class="mcp-list">
      {#each store.servers as server (server.id)}
        {@const review = store.reviews[server.id]}
        <li class="mcp-server" data-testid={`mcp-server-${server.id}`} class:is-off={!server.enabled}>
          <div class="mcp-server-summary">
            <div class="mcp-server-title">
              <Server class="icon-sm" aria-hidden="true" />
              <span class="mcp-server-name">{server.name}</span>
              <code>{server.id}</code>
              <span class="badge">{server.transport}</span>
              <span
                class:tone-ok={statusTone(server) === 'ok'}
                class:tone-warn={statusTone(server) === 'warn'}
                class:tone-off={statusTone(server) === 'off'}
                class="badge mcp-status">{statusLabel(server)}</span>
              {#if server.last_error}
                <span class="hint mcp-last-error">{server.last_error}</span>
              {/if}
            </div>
            <code class="mcp-target" dir="ltr">{displayTarget(server)}</code>
            <p class="hint">
              {approvedCount(server)} of {server.tool_count} observed {server.tool_count === 1 ? 'tool' : 'tools'} approved.
              {#if server.transport === 'http'}
                This server can receive data over the network.
              {:else}
                This server runs locally and inherits this machine's network access.
              {/if}
              {#if server.has_env || server.has_headers}
                Stored secrets: {server.has_env ? 'environment' : ''}{server.has_env && server.has_headers ? ' and ' : ''}{server.has_headers ? 'headers' : ''}.
              {/if}
            </p>
            <div class="mcp-server-actions">
              <Button
                variant="secondary"
                size="sm"
                onclick={() => void store.review(server.id)}
                disabled={store.busy !== '' || !server.enabled}
                label={`Review tools of ${server.name}`}
              >
                <ShieldCheck class="icon-sm" aria-hidden="true" />
                {review ? 'Review again' : 'Review tools'}
              </Button>
              <Button variant="ghost" size="sm" onclick={() => startEdit(server)} disabled={store.busy !== ''}>
                Edit
              </Button>
              <Button variant="ghost" size="sm" onclick={() => void store.toggle(server)} disabled={store.busy !== ''}>
                {server.enabled ? 'Turn off' : 'Turn on'}
              </Button>
              <Button variant="ghost" size="sm" onclick={() => void remove(server)} disabled={store.busy !== ''}>
                <Trash2 class="icon-sm" aria-hidden="true" />
                {confirmDelete === server.id ? 'Confirm delete' : 'Delete'}
              </Button>
            </div>
          </div>

          {#if review}
            <div class="mcp-review" data-testid={`mcp-review-panel-${server.id}`}>
              <p class="hint">
                The description below is shown verbatim. It is untrusted data: approving it means
                the model will see it as a tool description.
              </p>
              {#each review as tool (tool.name)}
                <article class="mcp-tool" data-testid={`mcp-tool-${server.id}-${tool.name}`}>
                  <div class="mcp-tool-head">
                    <code>{tool.name}</code>
                    <span
                      class="badge"
                      class:tone-ok={toolStateTone(tool.state) === 'ok'}
                      class:tone-warn={toolStateTone(tool.state) === 'warn'}
                    >{toolStateLabel(tool.state, tool.changed)}</span>
                  </div>
                  <p class="mcp-tool-description" dir="auto">{reviewDescription(tool)}</p>
                  <div class="mcp-tool-actions">
                    {#if tool.state === 'approved'}
                      <Button
                        variant="ghost"
                        size="sm"
                        onclick={() => void store.disable(server.id, tool)}
                        disabled={store.busy !== ''}
                      >Disable</Button>
                    {:else}
                      <Button
                        variant="secondary"
                        size="sm"
                        onclick={() => void store.approve(server.id, tool)}
                        disabled={store.busy !== ''}
                        label={`Approve ${tool.name}`}
                      >Approve this tool</Button>
                    {/if}
                  </div>
                </article>
              {/each}
            </div>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}

  {#if formOpen}
    <form class="mcp-form card" onsubmit={submit} data-testid="mcp-server-form">
      <h4>{editingId ? `Edit ${editingId}` : 'Add an MCP server'}</h4>
      {#if formErrors.length}
        <ul class="alert alert--error" role="alert">
          {#each formErrors as error (error)}<li>{error}</li>{/each}
        </ul>
      {/if}
      <div class="mcp-form-grid">
        <label class="field">
          <span>Id</span>
          <input class="input" bind:value={draft.id} disabled={editingId !== ''} placeholder="local-notes" autocomplete="off" />
        </label>
        <label class="field">
          <span>Name</span>
          <input class="input" bind:value={draft.name} placeholder="Local notes" autocomplete="off" />
        </label>
        <label class="field">
          <span>Transport</span>
          <select class="input" bind:value={draft.transport} disabled={editingId !== ''}>
            <option value="stdio">stdio (local command)</option>
            <option value="http">Streamable HTTP</option>
          </select>
        </label>
        {#if draft.transport === 'stdio'}
          <label class="field mcp-wide">
            <span>Command</span>
            <input class="input" bind:value={draft.command} placeholder="uvx" autocomplete="off" />
          </label>
          <label class="field mcp-wide">
            <span>Arguments — one per line, never a shell string</span>
            <textarea class="input" rows="3" bind:value={draft.argsText} placeholder="mcp-server-notes"></textarea>
          </label>
        {:else}
          <label class="field mcp-wide">
            <span>Endpoint — https, or http on 127.0.0.1 / ::1 / localhost</span>
            <input class="input" bind:value={draft.url} placeholder="https://mcp.example.com/mcp" autocomplete="off" />
          </label>
        {/if}
        <label class="field">
          <span>Enabled</span>
          <span class="check-row">
            <input type="checkbox" bind:checked={draft.enabled} />
            <span>{draft.enabled ? 'On' : 'Off'}</span>
          </span>
        </label>
      </div>

      <button type="button" class="mcp-secrets-toggle" onclick={toggleSecrets}>
        {showSecrets ? 'Hide' : 'Add'} environment and headers
      </button>
      {#if showSecrets}
        <div class="mcp-form-grid">
          {#if draft.transport === 'stdio'}
            <label class="field mcp-wide">
              <span>Environment — KEY=value per line, keys [A-Z_][A-Z0-9_]*</span>
              <textarea class="input" rows="2" bind:value={draft.envText} placeholder="NOTES_DIR=/Users/me/notes" autocomplete="off"></textarea>
            </label>
          {:else}
            <label class="field mcp-wide">
              <span>Headers — Name: value per line</span>
              <textarea class="input" rows="2" bind:value={draft.headersText} placeholder="Authorization: Bearer …" autocomplete="off"></textarea>
            </label>
          {/if}
        </div>
      {/if}
      <p class="hint">
        Values are write-only: they are saved in a 0600 file, sent to the server, and never
        returned by a route, a log or a tool result.{#if editingId} Leaving a secret box blank
        keeps the stored values.{/if}
      </p>
      <div class="mcp-form-actions">
        <Button variant="primary" size="sm" type="submit" disabled={store.busy !== ''}>
          {editingId ? 'Save changes' : 'Add server'}
        </Button>
        <Button variant="ghost" size="sm" type="button" onclick={closeForm} disabled={store.busy !== ''}>
          Cancel
        </Button>
      </div>
    </form>
  {/if}
</div>

<style>
  .mcp-settings {
    display: grid;
    gap: 10px;
  }

  .mcp-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 16px;
    flex-wrap: wrap;
  }

  .mcp-head h3 {
    margin: 0 0 4px;
    font-size: var(--fs-lg);
  }

  .mcp-head p {
    margin: 0;
    max-width: 78ch;
    color: var(--muted);
    font-size: var(--fs-base);
    line-height: 1.5;
  }

  .mcp-head-actions {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
  }

  .mcp-kill-switch {
    margin-top: 4px;
  }

  .mcp-list {
    display: grid;
    gap: 8px;
    margin: 4px 0 0;
    padding: 0;
    list-style: none;
  }

  .mcp-server {
    padding: 12px 14px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--surface-raised);
  }

  .mcp-server.is-off {
    opacity: 0.72;
  }

  .mcp-server-summary {
    display: grid;
    gap: 6px;
  }

  .mcp-server-title {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .mcp-server-name {
    font-size: var(--fs-lg);
    font-weight: 600;
  }

  .mcp-server-title code {
    color: var(--muted);
    font-size: var(--fs-md);
  }

  .mcp-target {
    display: block;
    max-width: 100%;
    overflow-wrap: anywhere;
    color: var(--text);
    font-size: var(--fs-md);
  }

  .mcp-last-error {
    color: var(--danger, #b3261e);
  }

  .mcp-server-actions,
  .mcp-tool-actions {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
    margin-top: 4px;
  }

  .mcp-review {
    margin-top: 12px;
    padding-top: 10px;
    border-top: 1px dashed var(--border);
    display: grid;
    gap: 8px;
  }

  .mcp-tool {
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--surface);
  }

  .mcp-tool-head {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .mcp-tool-description {
    margin: 6px 0 0;
    color: var(--muted);
    font-size: var(--fs-base);
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .badge.tone-ok {
    border-color: var(--accent);
    color: var(--accent-text);
  }

  .badge.tone-warn {
    border-color: #b3261e;
    color: #b3261e;
  }

  .badge.tone-off {
    color: var(--muted);
  }

  .mcp-form {
    display: grid;
    gap: 10px;
    margin-top: 8px;
    padding: 14px;
  }

  .mcp-form h4 {
    margin: 0;
    font-size: var(--fs-lg);
  }

  .mcp-form-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(210px, 1fr));
    gap: 10px;
  }

  .mcp-wide {
    grid-column: 1 / -1;
  }

  .mcp-secrets-toggle {
    justify-self: start;
    padding: 0;
    border: 0;
    background: none;
    color: var(--accent-text);
    font-size: var(--fs-base);
    font-weight: 600;
    cursor: pointer;
  }

  .mcp-form-actions {
    display: flex;
    gap: 8px;
  }

  .mcp-empty {
    padding: 10px 12px;
    border: 1px dashed var(--border);
    border-radius: var(--radius-sm);
  }
</style>
