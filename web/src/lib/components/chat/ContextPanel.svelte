<script lang="ts">
  import { untrack } from 'svelte';
  import { X } from '@lucide/svelte';
  import { app } from '../../app-state.svelte';
  import ProjectIcon from '../layout/ProjectIcon.svelte';
  import { memoryModeExplanations, memoryModeLabels } from '../../memory';
  import { faviconUrl, sourceDomain } from '../../sources';
  import { botConnectionLabel, botModelBinding } from '../../bots-state.svelte';
  import { formatBytes, formatTokens } from '../../format';
  import type { BotContextSectionName } from '../../api';
  import Button from '../ui/Button.svelte';

  const projectFolder = $derived(app.currentFolder);
  const effectiveContext = $derived(app.effectiveContext);

  // Bots M008: the Context toggle exists only for a bot's conversation, and the
  // preview belongs to that bot. It is read-only and never becomes a message.
  const bot = $derived(app.botForConversation(app.selectedConversationId));
  const botId = $derived(bot?.id ?? '');
  const branchId = $derived(app.conversationDetail?.conversation.selected_branch_id ?? '');
  const botPreview = $derived(bot ? app.botContextPreview(bot.id) : null);
  const botPreviewLoading = $derived(bot ? app.botContextPreviewLoading(bot.id) : false);
  const botPreviewError = $derived(bot ? app.botContextPreviewError(bot.id) : '');
  const botBinding = $derived(bot ? botModelBinding(bot) : null);
  const botConnection = $derived(
    botBinding ? botConnectionLabel(botBinding.connectionId, app.connections) : ''
  );

  // Memory M024: one label per contract section name. The map is a total
  // Record, so a section the contract can name cannot render an empty heading.
  const sectionLabels: Record<BotContextSectionName, string> = {
    summary: 'Summary',
    continuity: 'Continuity note',
    outcomes: 'Recent outcomes',
    team: 'Team',
    bot_memory: 'Bot memory',
    episodes: 'Recent episodes',
    owner_context: 'Owner context',
    procedures: 'Procedures',
    harness_development: 'Harness development',
    tail: 'Recent tail'
  };

  // Bots M012: a wake composes a different shape than an owner turn — it
  // retrieves against its trigger and reason, and it carries the outcomes
  // section. The panel defaults to the owner turn, which is the next run the
  // owner will actually send.
  let profile = $state<'chat' | 'wake'>('chat');
  let wakeReason = $state('');

  // Opening the panel, switching branch or switching profile is the only moment
  // it fetches. A failed refresh keeps the last preview and never blocks a
  // send. The load updates preview state, so it is untracked: reading and
  // writing the same record inside a tracked effect would re-trigger it.
  $effect(() => {
    const panel = app.contextPanel;
    const id = botId;
    const branch = branchId;
    const selected = profile;
    const reason = wakeReason;
    if (panel !== 'bot-context' || !id) return;
    untrack(() => {
      void app.loadBotContextPreview(id, branch, selected, reason);
    });
  });

  // Integration M015: the MCP consent belongs to the open conversation. It is
  // read when the panel opens or the conversation changes, not on every run.
  $effect(() => {
    const id = app.selectedConversationId;
    if (!id) return;
    untrack(() => {
      void app.loadMcpConsent();
    });
  });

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
          <p class="hint">Model web search is turned off in <a href="#/settings/search">Settings</a>.</p>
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
    {:else if app.contextPanel === 'bot-context'}
      <div class="context-section" role="tabpanel" aria-label="Bot context">
        <h2>Context the bot is given</h2>
        <p>
          Read-only. This is the context the bot is given for its next turn — not a message in this
          conversation, and not something the bot can edit.
        </p>
        {#if !bot}
          <p class="hint">This conversation is not a bot chat.</p>
        {:else}
          <div class="bot-context-profile" role="group" aria-label="Context profile">
            <button
              type="button"
              class="btn btn--sm"
              class:btn--ghost={profile !== 'chat'}
              aria-pressed={profile === 'chat'}
              data-context-profile="chat"
              onclick={() => (profile = 'chat')}
            >
              Owner turn
            </button>
            <button
              type="button"
              class="btn btn--sm"
              class:btn--ghost={profile !== 'wake'}
              aria-pressed={profile === 'wake'}
              data-context-profile="wake"
              onclick={() => (profile = 'wake')}
            >
              Wake
            </button>
          </div>
          {#if profile === 'wake'}
            <label class="field bot-context-reason">
              <span>Wake reason (used for retrieval)</span>
              <input
                class="input"
                type="text"
                maxlength="2000"
                placeholder="What this wake is about"
                aria-label="Wake reason for the context preview"
                bind:value={wakeReason}
              />
            </label>
          {/if}
          {#if botPreviewError}
            <p class="error-text" role="alert">{botPreviewError}</p>
            <div class="inline-actions">
              <Button
                variant="secondary"
                size="sm"
                onclick={() => void app.loadBotContextPreview(bot.id, branchId)}
              >
                Try again
              </Button>
              <span class="hint">A failed preview never blocks sending a message.</span>
            </div>
          {/if}
          {#if botPreviewLoading && !botPreview}
            <p class="hint">Loading the context the bot is given…</p>
          {:else if botPreview}
            <dl class="context-details">
              <div>
                <dt>Total</dt>
                <dd title="{botPreview.total_bytes} / {botPreview.budget_bytes} bytes">
                  {formatBytes(botPreview.total_bytes)} of {formatBytes(botPreview.budget_bytes)}
                </dd>
              </div>
              <div>
                <dt>Summary version</dt>
                <dd>{botPreview.summary_version === null ? 'No summary yet' : `v${botPreview.summary_version}`}</dd>
              </div>
              <div><dt>Continuity version</dt><dd>v{botPreview.continuity_version}</dd></div>
              <div><dt>Tail messages</dt><dd>{botPreview.tail_messages}</dd></div>
            </dl>
            <ul class="bot-context-sections" aria-label="Context sections">
              {#each botPreview.sections as section (section.section)}
                <li class="bot-context-section" data-context-section={section.section}>
                  <div class="bot-context-section-head">
                    <h3>{sectionLabels[section.section]}</h3>
                    <span
                      class="bot-context-size"
                      title="{section.bytes} / {section.cap_bytes} bytes"
                    >
                      {formatBytes(section.bytes)} of {formatBytes(section.cap_bytes)}
                    </span>
                    {#if section.truncated}
                      <span class="badge badge--warning" data-context-truncated>Truncated</span>
                    {/if}
                  </div>
                  <p class="hint">{section.detail}</p>
                </li>
              {/each}
            </ul>
            <div class="bot-context-memory" role="group" aria-label="Memory items">
              <h3>Memory items</h3>
              {#if botPreview.memory_items.length}
                <ul class="bot-context-memory-list">
                  {#each botPreview.memory_items as item (item.id)}
                    <li>
                      <span class="bot-context-memory-title">{item.title}</span>
                      <span class="hint">{item.kind}</span>
                      <span class="badge">{item.channel === 'bot' ? 'Bot memory' : 'Owner context'}</span>
                    </li>
                  {/each}
                </ul>
              {:else}
                <p class="hint">No memory items are included in this context.</p>
              {/if}
            </div>
            <p class="hint">
              Assembled for this preview; nothing here is stored as a prompt or added to the
              conversation.
            </p>
          {/if}
        {/if}
      </div>
    {:else if app.contextPanel === 'details'}
      <div class="context-section" role="tabpanel" aria-label="Details">
        <h2>Conversation details</h2>
        {#if bot}
          <div class="context-memory-policy" data-bot-binding>
            <h3>Bot model</h3>
            <dl class="context-details">
              {#if botBinding}
                <div><dt>Connection</dt><dd>{botConnection}</dd></div>
                <div><dt>Model</dt><dd>{botBinding.modelId}</dd></div>
              {:else}
                <div>
                  <dt>Model</dt>
                  <dd>No model bound yet — send the bot a message or choose one here.</dd>
                </div>
              {/if}
            </dl>
            <p class="hint">Read-only here. A wake reuses this binding; change it in Settings.</p>
          </div>
        {/if}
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
              checked={app.conversationDetail?.conversation.model_plugins !== false}
              disabled={!app.online}
              onchange={(event) => void app.toggleModelPlugins((event.currentTarget as HTMLInputElement).checked)}
            />
            <span>Let the model use plugins</span>
          </label>
          <p class="hint" id="conversation-model-plugins-help">
            On by default. Turn it off to stop advertising plugin tools in this chat. It does not connect a
            disabled plugin, and widget tool calls still ask before running. Changes apply to future runs only.
          </p>
          <label class="check-row">
            <input
              type="checkbox"
              aria-describedby="conversation-mcp-help"
              checked={!bot && app.mcpConsent}
              disabled={!app.online || app.mcpConsentLoading || Boolean(bot)}
              onchange={(event) => void app.toggleMcpConsent((event.currentTarget as HTMLInputElement).checked)}
            />
            <span>Let the model use MCP tools</span>
          </label>
          {#if bot}
            <p class="hint" id="conversation-mcp-help">
              MCP tools are unavailable in bot runs until per-bot grants and owner approvals are implemented.
            </p>
          {:else}
            <p class="hint" id="conversation-mcp-help">
              On by default for new chats. Turn this off to block this conversation from using MCP tools
              approved in Settings → Tools. Tool results are untrusted data.
            </p>
          {/if}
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
            <p class="hint">No plugins are enabled. Add one in <a href="#/settings/tools">Settings</a>.</p>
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
        {#if projectFolder}
          <div class="context-memory-policy">
            <div class="context-project-identity">
              <ProjectIcon icon={projectFolder.icon} color={projectFolder.color} size={16} />
              <strong>{projectFolder.name}</strong>
            </div>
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
          {#if app.contextKnown}
            <div><dt>Effective context</dt><dd>{app.contextMeasure} · {formatTokens(app.contextTokens)} / {formatTokens(app.contextTokenLimit)} tokens</dd></div>
          {/if}
          <div>
            <dt>Memory</dt>
            <dd>{app.currentConversation?.memory_enabled === false ? 'Off (incognito)' : 'On'}</dd>
          </div>
          {#if app.usage.input !== null || app.usage.output !== null}
            <div><dt>Last usage</dt><dd>{app.usage.input ?? '—'} in / {app.usage.output ?? '—'} out</dd></div>
          {/if}
        </dl>
        {#if effectiveContext && (effectiveContext.summary_version != null || effectiveContext.archived_messages > 0 || bot)}
          <div class="context-memory-policy context-summary" aria-label="Summary and archive">
            <h3>Summary and archive</h3>
            {#if effectiveContext.summary_version != null}
              <p class="hint">Summary v{effectiveContext.summary_version}{#if effectiveContext.summary_through_message_id}{' '}· through {effectiveContext.summary_through_message_id}{/if}</p>
            {/if}
            {#if effectiveContext.archived_messages > 0}
              <p class="hint">{effectiveContext.archived_messages} earlier turns summarized</p>
            {/if}
            {#if bot}
              <p class="hint">{effectiveContext.background_messages} background messages</p>
              {#if effectiveContext.dream}
                <p class="hint">Dream: {effectiveContext.dream.consecutive_failures} consecutive failures{#if effectiveContext.dream.paused}{' '}· paused{/if}</p>
              {/if}
            {/if}
          </div>
        {/if}
        {#if app.currentConversation?.memory_enabled === false}
          <p class="hint">
            Incognito is on: nothing is retrieved from memory and nothing new is saved. Tools, attachments,
            deep research, search, and export keep working.
          </p>
        {/if}
        {#if app.conversationDetail && app.conversationDetail.branches.length > 1}
          <label class="field">
            <span>Version</span>
            <select class="select" value={app.conversationDetail.conversation.selected_branch_id} onchange={(event) => void app.activateBranch(event.currentTarget.value)}>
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

<style>
  /* Bots M008: the inspector is a read-only list of bounded sections. */
  .bot-context-sections {
    display: grid;
    gap: 8px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .bot-context-section {
    display: grid;
    gap: 4px;
    min-width: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    padding: 6px 8px;
  }

  .bot-context-section-head {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 2px 8px;
    min-width: 0;
  }

  .bot-context-section-head h3 {
    margin: 0;
    font-size: 12px;
    font-weight: 650;
  }

  .bot-context-size {
    color: var(--muted);
    font: 11px/1.4 var(--font-mono);
  }

  .bot-context-memory {
    display: grid;
    gap: 4px;
    min-width: 0;
  }

  .bot-context-memory h3 {
    margin: 0;
    color: var(--muted);
    font-size: 11px;
    font-weight: 650;
    letter-spacing: 0.04em;
    text-transform: uppercase;
  }

  .bot-context-memory-list {
    display: grid;
    gap: 4px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .bot-context-memory-list li {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    justify-content: space-between;
    gap: 4px 10px;
    min-width: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    padding: 4px 8px;
  }

  .bot-context-memory-title {
    overflow: hidden;
    min-width: 0;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
