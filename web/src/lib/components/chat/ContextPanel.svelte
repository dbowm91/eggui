<script lang="ts">
  import { X } from '@lucide/svelte';
  import { app } from '../../app-state.svelte';
  import { memoryModeExplanations, memoryModeLabels } from '../../memory';
  import { faviconUrl, sourceDomain } from '../../sources';
  import Button from '../ui/Button.svelte';

  const projectFolder = $derived(app.currentFolder);
  const conversationMemoryOn = $derived(app.currentConversation?.memory_enabled !== false);

  function changeFolder(event: Event) {
    void app.moveToFolder((event.currentTarget as HTMLSelectElement).value);
  }
</script>

<aside class="context-panel" aria-label="Conversation context">
  <div class="context-panel-head">
    <span class="context-panel-kicker">Context</span>
    <button class="btn btn--ghost btn--icon btn--sm" type="button" aria-label="Close context panel" onclick={() => app.closeContextPanel()}>
      <X class="icon-sm" aria-hidden="true" />
    </button>
  </div>

  <div class="context-panel-body">
    {#if app.contextPanel === 'instructions'}
      <div class="context-section" role="tabpanel" aria-label="Instructions">
        <h2>Conversation instructions</h2>
        <p>Optional tone and task guidance. Stored per conversation and sent as a separate system message.</p>
        <form class="context-section" onsubmit={(event) => void app.saveInstructions(event)}>
          <label class="sr-only" for="instructions-body">Conversation instructions</label>
          <textarea
            id="instructions-body"
            class="textarea"
            bind:value={app.instructionsDraft}
            maxlength="8000"
            rows="7"
            placeholder="Optional tone and task guidance…"
          ></textarea>
          <div class="inline-actions">
            <Button variant="primary" type="submit" disabled={app.instructionsSaving || !app.online}>
              {app.instructionsSaving ? 'Saving…' : 'Save instructions'}
            </Button>
            <span class="hint">Up to 8,000 characters</span>
          </div>
        </form>
        <label class="check-row">
          <input
            type="checkbox"
            checked={app.webSearchEnabled && Boolean(app.conversationDetail?.conversation.model_web_search)}
            disabled={!app.eggsearchEnabled || !app.webSearchEnabled}
            onchange={(event) => void app.toggleModelWebSearch((event.currentTarget as HTMLInputElement).checked)}
          />
          <span>Let the model search the web for this conversation</span>
        </label>
        {#if !app.webSearchEnabled}
          <p class="hint">Model web search is turned off in <a href="#/settings">Settings</a>.</p>
        {:else if !app.eggsearchEnabled}
          <p class="hint">{app.eggsearchMessage}</p>
          {#if app.eggsearchConfigured && app.eggsearchEndpoint}
            <p class="hint">Endpoint: <code>{app.eggsearchEndpoint}</code></p>
            <Button variant="ghost" size="sm" onclick={() => void app.refreshEggsearchStatus()} disabled={app.eggsearchBusy}>
              {app.eggsearchBusy ? 'Checking…' : 'Check again'}
            </Button>
          {/if}
        {:else}
          <p class="hint">
            Web search is ready{app.eggsearchVersion ? ` (Eggsearch ${app.eggsearchVersion})` : ''}. Tool use is opt-in and limited to search and fetch.
          </p>
        {/if}
      </div>
    {:else if app.contextPanel === 'sources'}
      <div class="context-section" role="tabpanel" aria-label="Sources">
        <h2>Web sources</h2>
        {#if app.eggsearchEnabled}
          <p>External sources are untrusted. Search explicitly, then choose up to five excerpts for the next response.</p>
          <form class="context-section" onsubmit={(event) => void app.runWebSearch(event)}>
            <label class="sr-only" for="web-search-query">Search web for this conversation</label>
            <input
              id="web-search-query"
              class="input"
              bind:value={app.webSearchQuery}
              maxlength="512"
              placeholder="Search external sources…"
            />
            <Button variant="secondary" type="submit" disabled={app.webSearchBusy || !app.webSearchQuery.trim()}>
              {app.webSearchBusy ? 'Searching…' : 'Search web'}
            </Button>
          </form>
          {#if app.webWarnings.length}
            <p class="hint">{app.webWarnings.join(' · ')}</p>
          {/if}
          {#each app.webEvidence as source (source.id)}
            <article class="source-card">
              <div class="source-card-head">
                <img class="source-card-favicon" src={faviconUrl(source.url)} alt="" loading="lazy" decoding="async" />
                <div class="source-card-copy">
                  <h3><a href={source.url} target="_blank" rel="noopener noreferrer" title={source.url}>{source.title}</a></h3>
                  <span class="source-url">{sourceDomain(source.url)}</span>
                </div>
              </div>
              <p>{source.snippet}</p>
              {#if source.content_snapshot}
                <details>
                  <summary class="hint">Fetched excerpt</summary>
                  <pre>{source.content_snapshot}</pre>
                  <span class="hint">SHA-256 · {source.snapshot_sha256}</span>
                </details>
              {/if}
              <div class="source-actions">
                {#if !source.content_snapshot}
                  <Button variant="ghost" size="sm" onclick={() => void app.fetchWebSource(source.id)} disabled={app.webSearchBusy}>
                    Fetch excerpt
                  </Button>
                {/if}
                <label class="check-row">
                  <input
                    type="checkbox"
                    checked={app.selectedEvidenceIds.includes(source.id)}
                    onchange={() => app.toggleEvidence(source.id)}
                  />
                  <span>Include in next response</span>
                </label>
              </div>
            </article>
          {/each}
          {#if !app.webEvidence.length}
            <div class="empty-state">
              <p>No sources yet. Search above to find external evidence.</p>
            </div>
          {/if}
        {:else}
          <p>{app.eggsearchMessage}</p>
          {#if app.eggsearchConfigured && app.eggsearchEndpoint}
            <p class="hint">Endpoint: <code>{app.eggsearchEndpoint}</code></p>
            <Button variant="ghost" size="sm" onclick={() => void app.refreshEggsearchStatus()} disabled={app.eggsearchBusy}>
              {app.eggsearchBusy ? 'Checking…' : 'Check again'}
            </Button>
          {/if}
        {/if}
      </div>
    {:else if app.contextPanel === 'details'}
      <div class="context-section" role="tabpanel" aria-label="Details">
        <h2>Conversation details</h2>
        <div class="context-memory-policy">
          <h3>Response features</h3>
          <label class="check-row">
            <input
              type="checkbox"
              aria-describedby="conversation-model-ui-help"
              checked={app.conversationDetail?.conversation.model_ui !== false}
              disabled={!app.online}
              onchange={(event) => void app.toggleModelUi((event.currentTarget as HTMLInputElement).checked)}
            />
            <span>Charts and widgets</span>
          </label>
          <p class="hint" id="conversation-model-ui-help">
            Lets the model include charts and simple widgets in its answer. Nothing is executed.
          </p>
          <label class="check-row">
            <input
              type="checkbox"
              aria-describedby="conversation-model-plugins-help"
              checked={app.conversationDetail?.conversation.model_plugins === true}
              disabled={!app.online}
              onchange={(event) => void app.toggleModelPlugins((event.currentTarget as HTMLInputElement).checked)}
            />
            <span>Let the model use plugins</span>
          </label>
          <p class="hint" id="conversation-model-plugins-help">
            Advertises tools from enabled plugins. Turning this on does not connect a disabled plugin, and
            widget tool calls still ask before running. Changes apply to future runs only.
          </p>
          {#if app.enabledPlugins.length}
            <ul class="context-plugin-list" aria-label="Enabled plugins">
              {#each app.enabledPlugins as plugin (plugin.id)}
                <li>
                  <span dir="auto">{plugin.name}</span>
                  <span class="hint">{plugin.connected ? `${plugin.tool_count} tool${plugin.tool_count === 1 ? '' : 's'}` : 'Not connected'}</span>
                </li>
              {/each}
            </ul>
          {:else}
            <p class="hint">No plugins are enabled. Add one in <a href="#/settings">Settings</a>.</p>
          {/if}
          <p class="hint">Changes apply to future runs only.</p>
        </div>
        <label class="field">
          <span>Project</span>
          <select class="select" aria-label="Conversation project" value={app.currentConversation?.folder_id ?? ''} onchange={changeFolder}>
            <option value="">No project</option>
            {#each app.folders as folder (folder.id)}
              <option value={folder.id}>{folder.name}</option>
            {/each}
          </select>
        </label>
        <div class="context-memory-policy">
          <h3>Conversation memory</h3>
          <label class="check-row">
            <input
              type="checkbox"
              aria-label="Use memory for this conversation"
              aria-describedby="conversation-memory-help"
              checked={conversationMemoryOn}
              disabled={app.isGenerating || app.memoryToggleBusy}
              onchange={(event) => void app.setConversationMemoryEnabled((event.currentTarget as HTMLInputElement).checked)}
            />
            <span>Use memory for this conversation</span>
          </label>
          <div class="inline-actions">
            {#if app.memoryToggleBusy}
              <span class="hint">Saving…</span>
            {:else if conversationMemoryOn}
              <span class="badge">Memory on</span>
            {:else}
              <span class="badge badge--warning">Memory off</span>
            {/if}
          </div>
          <p class="hint" id="conversation-memory-help">
            {#if conversationMemoryOn}
              Eligible memories may be retrieved for future responses. Changes apply to future runs only.
            {:else}
              No memory block, memory search, or automatic capture for future runs. This chat stays saved,
              searchable, and exportable; tools, attachments, and deep-research artifacts still persist.
              Changes apply to future runs only, and re-enabling does not learn from earlier turns.
            {/if}
          </p>
          {#if !conversationMemoryOn}
            <p class="hint">
              This is different from <a href="#/incognito">Incognito chat</a>, which keeps no local transcript at all.
            </p>
          {/if}
          {#if conversationMemoryOn && projectFolder?.memory_mode === 'off'}
            <p class="hint">This project also turns memory off for its chats.</p>
          {/if}
          {#if conversationMemoryOn && !app.memoryEnabled}
            <p class="hint">Global memory is paused in Settings. Project memory is unaffected.</p>
          {/if}
          {#if app.isGenerating}
            <p class="hint">Wait for the current response to finish before changing memory for this chat.</p>
          {/if}
        </div>
        {#if projectFolder}
          <div class="context-memory-policy">
            <h3>Project memory</h3>
            <dl class="context-details">
              <div><dt>Mode</dt><dd>{memoryModeLabels[projectFolder.memory_mode]}</dd></div>
              {#if projectFolder.memory_mode === 'inherit_global'}
                <div>
                  <dt>Inheritance</dt>
                  <dd><span class="badge badge--accent">Inherited global</span></dd>
                </div>
              {/if}
            </dl>
            <p class="hint">{memoryModeExplanations[projectFolder.memory_mode]}</p>
            {#if projectFolder.memory_mode === 'inherit_global'}
              <p class="hint">
                Project memory and the project summary are used first; eligible global memory may follow. Global
                memory is never written from a project chat.
              </p>
            {/if}
            {#if !app.memoryEnabled}
              <p class="hint">Global memory is paused in Settings. Project memory in this project is unaffected.</p>
            {/if}
            <Button
              variant="secondary"
              size="sm"
              onclick={() => void app.openMemorySettings(projectFolder.id)}
            >
              Open project memory settings
            </Button>
          </div>
        {/if}
        <dl class="context-details">
          <div><dt>Model</dt><dd>{app.selectedModelId || 'Not selected'}</dd></div>
          <div><dt>Connection</dt><dd>{app.selectedConnection?.name ?? 'Not selected'}</dd></div>
          <div><dt>Messages</dt><dd>{app.conversationDetail?.messages.length ?? 0}</dd></div>
          <div><dt>Context</dt><dd>{app.contextTokens.toLocaleString()} / {app.contextTokenLimit.toLocaleString()} tokens</dd></div>
          {#if app.currentConversation?.memory_enabled === false}
            <div>
              <dt>Memory</dt>
              <dd><span class="badge badge--warning">Memory off</span></dd>
            </div>
          {:else}
            <div><dt>Memory</dt><dd>On for this conversation</dd></div>
          {/if}
          {#if app.usage.input !== null || app.usage.output !== null}
            <div><dt>Last usage</dt><dd>{app.usage.input ?? '—'} in / {app.usage.output ?? '—'} out</dd></div>
          {/if}
        </dl>
        {#if app.conversationDetail && app.conversationDetail.branches.length > 1}
          <label class="field">
            <span>Version</span>
            <select class="select" value={app.conversationDetail.conversation.selected_branch_id} onchange={(event) => void app.changeBranch(event)}>
              {#each app.conversationDetail.branches as branch (branch.id)}
                <option value={branch.id}>{branch.name}</option>
              {/each}
            </select>
          </label>
        {/if}
      </div>
    {/if}
  </div>
</aside>
