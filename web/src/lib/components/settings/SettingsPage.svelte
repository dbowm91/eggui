<script lang="ts">
  import { onMount } from 'svelte';
  import { Download, Globe2, Upload } from '@lucide/svelte';
  import type { AttachmentCapabilityValue, WebSearchTier } from '../../api';
  import { app } from '../../app-state.svelte';
  import { scheduledState } from '../../scheduled-state.svelte';
  import { formatBytes } from '../../format';
  import { theme } from '../../theme.svelte';
  import Button from '../ui/Button.svelte';
  import ThemeControl from '../ui/ThemeControl.svelte';
  import MemoryManager from './MemoryManager.svelte';
  import PluginSettings from './PluginSettings.svelte';

  let customCapabilityKey = $state('');
  let customCapabilityValue = $state<AttachmentCapabilityValue>('images_allowed');

  const capabilityRows = $derived(
    app.connections.flatMap(connection =>
      (app.modelsByConnection[connection.id] ?? []).map(model => {
        const key = `${connection.id}:${model.id}`;
        return {
          key,
          connection: connection.name,
          model: model.id,
          detected: model.image_capability ?? 'unknown',
          source: model.capability_source ?? 'unknown',
          override: app.attachmentCapabilities[key] ?? ''
        };
      })
    )
  );

  function capabilityValue(event: Event, key: string) {
    const value = (event.currentTarget as HTMLSelectElement).value;
    void app.setAttachmentCapability(key, value === '' ? null : value as AttachmentCapabilityValue);
  }

  function addCapabilityOverride(event: SubmitEvent) {
    event.preventDefault();
    const key = customCapabilityKey.trim();
    if (!key) return;
    void app.setAttachmentCapability(key, customCapabilityValue).then(() => {
      customCapabilityKey = '';
    });
  }

  onMount(() => {
    void app.loadAttachmentStorage();
  });

  let standardDeadline = $state<number | undefined>(app.webSearchStandardDeadline);
  let thoroughDeadline = $state<number | undefined>(app.webSearchThoroughDeadline);
  let deepDeadlineMinutes = $state<number | undefined>(app.deepResearchDeadlineMinutes);
  let resolverDomains = $state(app.webSearchResolverDomains);
  let subagentModel = $state(app.webSearchSubagentModel);
  let subagentMaxGlobal = $state<number | undefined>(app.webSearchSubagentMaxGlobal);
  let subagentMaxPerRun = $state<number | undefined>(app.webSearchSubagentMaxPerRun);

  $effect(() => {
    standardDeadline = app.webSearchStandardDeadline;
  });

  $effect(() => {
    thoroughDeadline = app.webSearchThoroughDeadline;
  });

  $effect(() => {
    deepDeadlineMinutes = app.deepResearchDeadlineMinutes;
  });

  $effect(() => {
    resolverDomains = app.webSearchResolverDomains;
  });

  $effect(() => {
    subagentModel = app.webSearchSubagentModel;
  });

  $effect(() => {
    subagentMaxGlobal = app.webSearchSubagentMaxGlobal;
  });

  $effect(() => {
    subagentMaxPerRun = app.webSearchSubagentMaxPerRun;
  });

  async function changeWebSearchTier(event: Event) {
    const select = event.currentTarget as HTMLSelectElement;
    await app.setWebSearchMaxTier(select.value as WebSearchTier);
    select.value = app.webSearchMaxTier;
  }

  function saveWebSearchDeadlines(event: SubmitEvent) {
    event.preventDefault();
    void app.setWebSearchDeadlines(Number(standardDeadline), Number(thoroughDeadline));
  }

  function saveDeepResearchDeadline(event: SubmitEvent) {
    event.preventDefault();
    void app.setDeepResearchDeadline(Number(deepDeadlineMinutes));
  }

  function saveResolverDomains(event: SubmitEvent) {
    event.preventDefault();
    void app.setWebSearchResolverDomains(resolverDomains);
  }

  function saveSubagentModel(event: SubmitEvent) {
    event.preventDefault();
    void app.setWebSearchSubagentModel(subagentModel);
  }

  function saveSubagentConcurrency(event: SubmitEvent) {
    event.preventDefault();
    void app.setWebSearchConcurrency(Number(subagentMaxGlobal), Number(subagentMaxPerRun));
  }
</script>

<div class="page-scroll">
  <div class="page-container">
    <header class="page-header">
      <div>
        <p class="eyebrow">Workspace</p>
        <h1>Settings</h1>
        <p>Appearance, memory, local data, and keyboard shortcuts for this EggUI workspace.</p>
      </div>
    </header>

    <div class="settings-grid">
      <section class="card settings-section" aria-labelledby="appearance-title">
        <h2 id="appearance-title">Appearance</h2>
        <p>Choose a cyber palette. Each theme is saved in this browser.</p>
        <div class="settings-row">
          <div class="settings-row-label">
            <h3>Theme</h3>
            <p>Saved locally in this browser. The current page is using {theme.label}.</p>
          </div>
          <ThemeControl />
        </div>
      </section>

      <section class="card settings-section" aria-labelledby="tools-title">
        <h2 id="tools-title">Tools</h2>
        <p>Model capabilities available across conversations.</p>
        <div class="settings-row">
          <div class="settings-row-label">
            <h3>Web search in chats</h3>
            <p>On by default. Models receive Eggsearch's <code>web_search</code> and <code>web_fetch</code> tools when Eggsearch is ready. Turn this off to withdraw those tools from every chat; the Sources panel still offers explicit search and fetch.</p>
          </div>
          <label class="check-row">
            <input
              type="checkbox"
              aria-label="Web search in chats"
              checked={app.webSearchEnabled}
              disabled={app.webSearchSettingBusy}
              onchange={(event) => void app.setWebSearchEnabled(event)}
            />
            <span>{app.webSearchEnabled ? 'On' : 'Off'}</span>
          </label>
        </div>
        <p class="hint"><Globe2 class="icon-sm" aria-hidden="true" /> {app.eggsearchMessage}</p>
        {#if !app.eggsearchEnabled && app.eggsearchConfigured && app.eggsearchEndpoint}
          <p class="hint">Endpoint: <code>{app.eggsearchEndpoint}</code></p>
          <Button variant="ghost" size="sm" onclick={() => void app.refreshEggsearchStatus()} disabled={app.eggsearchBusy}>
            {app.eggsearchBusy ? 'Checking…' : 'Check again'}
          </Button>
        {/if}

        <div class="settings-row">
          <div class="settings-row-label">
            <h3>Attachment file tools</h3>
            <p>On by default. Models can list, search and read documents attached to the current conversation with three read-only local tools. Turning this off keeps the inline excerpts but stops the model from browsing files. Deep research never reads attachments.</p>
          </div>
          <label class="check-row">
            <input
              type="checkbox"
              aria-label="Attachment file tools"
              checked={app.attachmentToolsEnabled}
              disabled={app.attachmentToolsBusy}
              onchange={(event) => void app.setAttachmentToolsEnabled(event)}
            />
            <span>{app.attachmentToolsEnabled ? 'On' : 'Off'}</span>
          </label>
        </div>

        <div class="settings-subsection" aria-labelledby="research-depth-title">
          <div class="settings-row">
            <div class="settings-row-label">
              <h3 id="research-depth-title">Research depth</h3>
              <p id="research-depth-help">
                Regular chat search starts automatically and may extend itself to Thorough for multi-step questions.
                Deep research remains a separate mode you start explicitly; there is no tier picker in the composer.
              </p>
            </div>
            <label class="field research-depth-select">
              <span>Maximum search tier</span>
              <select
                class="select"
                value={app.webSearchMaxTier}
                disabled={app.webSearchAdvancedBusy}
                aria-describedby="research-depth-help"
                onchange={(event) => void changeWebSearchTier(event)}
              >
                <option value="thorough">Thorough allowed</option>
                <option value="standard">Standard only</option>
              </select>
            </label>
          </div>

          <form class="deadline-controls" onsubmit={saveWebSearchDeadlines}>
            <label class="field">
              <span>Standard deadline (seconds)</span>
              <input
                class="input"
                type="number"
                min="60"
                max="600"
                step="1"
                inputmode="numeric"
                bind:value={standardDeadline}
                disabled={app.webSearchAdvancedBusy}
                aria-describedby="research-deadline-help"
              />
            </label>
            <label class="field">
              <span>Thorough deadline (seconds)</span>
              <input
                class="input"
                type="number"
                min="300"
                max="1200"
                step="1"
                inputmode="numeric"
                bind:value={thoroughDeadline}
                disabled={app.webSearchAdvancedBusy}
                aria-describedby="research-deadline-help"
              />
            </label>
            <Button variant="secondary" type="submit" disabled={app.webSearchAdvancedBusy}>
              {app.webSearchAdvancedBusy ? 'Saving…' : 'Save deadlines'}
            </Button>
          </form>
          <p class="hint research-depth-note" id="research-deadline-help">
            Deadlines are wall-clock seconds for one regular-search run. Standard accepts 60–600; Thorough accepts
            300–1200. Values must be whole seconds.
          </p>

          <form class="deadline-controls" onsubmit={saveDeepResearchDeadline}>
            <label class="field">
              <span>Deep research deadline (minutes)</span>
              <input
                class="input"
                type="number"
                min="10"
                max="60"
                step="1"
                inputmode="numeric"
                bind:value={deepDeadlineMinutes}
                disabled={app.deepResearchDeadlineBusy}
                aria-describedby="deep-research-deadline-help"
              />
            </label>
            <Button variant="secondary" type="submit" disabled={app.deepResearchDeadlineBusy}>
              {app.deepResearchDeadlineBusy ? 'Saving…' : 'Save deep deadline'}
            </Button>
          </form>
          <p class="hint research-depth-note" id="deep-research-deadline-help">
            The explicit deep-research wall clock accepts 10–60 minutes (default 20). A run stops discovery, writing,
            and verification at its stage deadlines and delivers the report it has, marked draft when the audit fails.
            Deep runs can take 10–20+ minutes.
          </p>

          <form class="deadline-controls" onsubmit={saveResolverDomains}>
            <label class="field resolver-domains-field">
              <span>Extra resolver domains (optional)</span>
              <input
                class="input"
                type="text"
                maxlength="4000"
                placeholder="example.com, docs.example.com"
                bind:value={resolverDomains}
                disabled={app.webSearchAdvancedBusy}
                aria-describedby="resolver-domains-help"
              />
            </label>
            <Button variant="secondary" type="submit" disabled={app.webSearchAdvancedBusy}>
              {app.webSearchAdvancedBusy ? 'Saving…' : 'Save domains'}
            </Button>
          </form>
          <p class="hint research-depth-note" id="resolver-domains-help">
            Comma-separated hostnames. The curated allowlist (GitHub, GitLab, Codeberg, crates.io, docs.rs, PyPI,
            npm, Wikipedia, arXiv, DOI/Crossref) always applies; these hosts only extend which registry-derived
            URLs can become resolver evidence. Maximum 32 hosts.
          </p>

          <div class="settings-subsection subagent-settings" aria-labelledby="search-subagent-title">
            <div class="settings-row">
              <div class="settings-row-label">
                <h3 id="search-subagent-title">Search subagent</h3>
                <p id="search-subagent-help">
                  A bounded retrieval worker for multi-step questions. It returns a cited evidence bundle and
                  cannot spawn other workers, run code, or touch this workspace. It uses this chat's model by
                  default.
                </p>
              </div>
              <label class="check-row">
                <input
                  type="checkbox"
                  aria-label="Search subagent"
                  checked={app.webSearchSubagentEnabled}
                  disabled={app.webSearchSubagentBusy}
                  onchange={(event) => void app.setWebSearchSubagentEnabled((event.currentTarget as HTMLInputElement).checked)}
                />
                <span>{app.webSearchSubagentEnabled ? 'On' : 'Off'}</span>
              </label>
            </div>

            <form class="subagent-model-controls" onsubmit={saveSubagentModel}>
              <label class="field">
                <span>Subagent model (optional)</span>
                <input
                  class="input"
                  type="text"
                  maxlength="300"
                  placeholder="same as this chat's model"
                  bind:value={subagentModel}
                  disabled={app.webSearchSubagentBusy}
                  aria-describedby="search-subagent-help"
                />
              </label>
              <Button variant="secondary" type="submit" disabled={app.webSearchSubagentBusy}>
                {app.webSearchSubagentBusy ? 'Saving…' : 'Save'}
              </Button>
            </form>
            <p class="hint subagent-note">
              Leave the model blank to use this chat's model. A value may be a model ID, or
              <code>connection:model</code> to use another configured connection.
            </p>

            <form class="subagent-concurrency-controls" onsubmit={saveSubagentConcurrency}>
              <label class="field">
                <span>Max workers globally</span>
                <input
                  class="input"
                  type="number"
                  min="1"
                  max="20"
                  step="1"
                  inputmode="numeric"
                  bind:value={subagentMaxGlobal}
                  disabled={app.webSearchSubagentBusy}
                  aria-describedby="search-concurrency-help"
                />
              </label>
              <label class="field">
                <span>Max workers per run</span>
                <input
                  class="input"
                  type="number"
                  min="1"
                  max="5"
                  step="1"
                  inputmode="numeric"
                  bind:value={subagentMaxPerRun}
                  disabled={app.webSearchSubagentBusy}
                  aria-describedby="search-concurrency-help"
                />
              </label>
              <Button variant="secondary" type="submit" disabled={app.webSearchSubagentBusy}>
                {app.webSearchSubagentBusy ? 'Saving…' : 'Save concurrency'}
              </Button>
            </form>
            <p class="hint subagent-note" id="search-concurrency-help">
              Currently {app.webSearchSubagentMaxGlobal} globally and {app.webSearchSubagentMaxPerRun} per run.
              Bounds: 1–20 global, 1–5 per run; values must be whole numbers.
              These limits bound parallel search workers. Regular chat still escalates automatically, and
              deep research remains a separate mode.
            </p>
          </div>
        </div>
      </section>

      <section class="card settings-section" aria-labelledby="attachments-title">
        <h2 id="attachments-title">Attachments</h2>
        <p>Image sending is resolved per connection and model. Provider metadata and <code>EGGUI_VISION_MODELS</code> are used when present; an override here wins. Unknown blocks image attachment rather than failing after upload.</p>
        {#each capabilityRows as row (row.key)}
          <div class="settings-row">
            <div class="settings-row-label">
              <h3>{row.model}</h3>
              <p>{row.connection} · detected: {row.detected} ({row.source})</p>
            </div>
            <label class="field">
              <span>Image capability</span>
              <select class="select" value={row.override} onchange={(event) => capabilityValue(event, row.key)}>
                <option value="">Use detected ({row.detected})</option>
                <option value="images_allowed">Allow images</option>
                <option value="images_blocked">Block images</option>
              </select>
            </label>
          </div>
        {/each}
        {#if !capabilityRows.length}
          <p class="hint">Discover a connection's models to see their detected image capability. You can still add an override by ID.</p>
        {/if}
        <form class="import-controls" onsubmit={addCapabilityOverride}>
          <label class="field">
            <span>Connection:model override</span>
            <input class="input" bind:value={customCapabilityKey} maxlength="300" placeholder="connection_id:model_id" />
          </label>
          <label class="field">
            <span>Capability</span>
            <select class="select" bind:value={customCapabilityValue}>
              <option value="images_allowed">Allow images</option>
              <option value="images_blocked">Block images</option>
            </select>
          </label>
          <Button variant="secondary" type="submit" disabled={!customCapabilityKey.trim()}>Save override</Button>
        </form>
      </section>

      <section class="card settings-section" aria-labelledby="storage-title">
        <h2 id="storage-title">Storage</h2>
        <p>Files live outside the web root in the local data directory. A message can include eight files; each file is limited to 25 MiB.</p>
        {#if app.attachmentStorage}
          <div class="settings-row">
            <div class="settings-row-label">
              <h3>Attachment objects</h3>
              <p>
                {app.attachmentStorage.objects.toLocaleString()} of {app.attachmentStorage.limit_objects.toLocaleString()} objects ·
                {formatBytes(app.attachmentStorage.bytes)} of {formatBytes(app.attachmentStorage.limit_bytes)}
              </p>
            </div>
            <Button variant="secondary" onclick={() => void app.removeUnusedAttachments()} disabled={app.attachmentStorageBusy}>
              {app.attachmentStorageBusy ? 'Removing…' : 'Remove unused attachments'}
            </Button>
          </div>
          <p class="hint">Removes only unreferenced objects older than 24 hours. Files a message references are never removed, and deleting the conversation frees its objects.</p>
        {:else}
          <Button variant="secondary" onclick={() => void app.loadAttachmentStorage()} disabled={app.attachmentStorageBusy}>
            {app.attachmentStorageBusy ? 'Loading…' : 'Check storage'}
          </Button>
        {/if}
      </section>

      <section class="card settings-section" aria-labelledby="scheduled-title">
        <h2 id="scheduled-title">Scheduled tasks</h2>
        <p>Tasks run only while the EggUI server is running. No browser or system notification is delivered while this page is closed; the result and notification are waiting in the app and in the bell when you return.</p>
        <label class="check-row">
          <input
            type="checkbox"
            checked={app.scheduledTasksEnabled}
            disabled={app.scheduledSettingsBusy === 'scheduled_tasks_enabled'}
            onchange={event => void app.updateScheduledSettings(
              { scheduled_tasks_enabled: (event.currentTarget as HTMLInputElement).checked },
              (event.currentTarget as HTMLInputElement).checked ? 'Scheduled tasks enabled.' : 'Scheduled tasks turned off.'
            )}
          />
          <span>Allow scheduled tasks<span class="hint">Turning this off keeps existing tasks visible and editable but starts nothing new.</span></span>
        </label>
        <label class="check-row">
          <input
            type="checkbox"
            checked={app.scheduledTaskModelCreation}
            disabled={app.scheduledSettingsBusy === 'scheduled_task_model_creation'}
            onchange={event => void app.updateScheduledSettings(
              { scheduled_task_model_creation: (event.currentTarget as HTMLInputElement).checked },
              (event.currentTarget as HTMLInputElement).checked ? 'The model can create tasks.' : 'Task creation is owner-only.'
            )}
          />
          <span>Let the model create tasks from chat<span class="hint">The model can create one task per message. It can never edit, pause or delete a task.</span></span>
        </label>
        <label class="check-row">
          <input
            type="checkbox"
            checked={app.taskNotificationsEnabled}
            disabled={app.scheduledSettingsBusy === 'task_notifications_enabled'}
            onchange={event => void app.updateScheduledSettings(
              { task_notifications_enabled: (event.currentTarget as HTMLInputElement).checked },
              (event.currentTarget as HTMLInputElement).checked ? 'Task notifications enabled.' : 'Task notifications turned off.'
            )}
          />
          <span>Task notifications<span class="hint">When off, scheduled runs cannot create notifications and are told so.</span></span>
        </label>
        <div class="settings-row">
          <div class="settings-row-label">
            <h3>Default timezone</h3>
            <p>{app.taskTimezone || 'Not set yet — new tasks default to UTC until you choose.'}</p>
          </div>
          <div class="scheduled-settings-actions">
            <Button variant="secondary" onclick={() => void app.useBrowserTimezone()} disabled={app.scheduledSettingsBusy === 'timezone'}>
              Use browser timezone
            </Button>
          </div>
        </div>
        <div class="settings-row">
          <div class="settings-row-label">
            <h3>Browser notifications</h3>
            <p>
              {#if scheduledState.permission === 'unsupported'}
                This browser does not support notifications. The in-app bell still works.
              {:else if scheduledState.permission === 'granted'}
                Permission granted. Browser notifications appear only while this page is open and hidden.
              {:else if scheduledState.permission === 'denied'}
                Permission denied. Notifications stay in the in-app bell; allow them in the browser's site settings to enable the popup.
              {:else}
                Permission not requested. The in-app bell works without it.
              {/if}
            </p>
          </div>
          <div class="scheduled-settings-actions">
            {#if scheduledState.permission === 'default'}
              <Button variant="secondary" onclick={() => void scheduledState.requestPermission()}>
                Enable browser notifications
              </Button>
            {:else if scheduledState.permission === 'granted'}
              <Button variant="secondary" onclick={() => scheduledState.showTestNotification()}>
                Send a test notification
              </Button>
            {/if}
          </div>
        </div>
        <p class="hint">Browser notifications need a secure context (loopback counts) and an open page. EggUI does not register a service worker, push subscription, email or mobile push.</p>
      </section>

      <MemoryManager />

      <section class="card settings-section" aria-labelledby="plugins-title">
        <h2 id="plugins-title">Plugins</h2>
        <p>Loopback MCP Apps servers can offer tools and sandboxed widgets inside chats. Plugins are opt-in per conversation.</p>
        <PluginSettings />
      </section>

      <section class="card settings-section" aria-labelledby="data-title">
        <h2 id="data-title">Local data</h2>
        <p>Conversations, runs, drafts, and attachments live in the local EggUI data directory. Provider configuration is excluded from exports.</p>
        <div class="settings-row">
          <div class="settings-row-label">
            <h3>Export conversations</h3>
            <p>Download a checksummed JSON archive of conversation and run history.</p>
          </div>
          <Button variant="secondary" onclick={() => void app.downloadExport()}>
            <Download class="icon-sm" aria-hidden="true" /> Export JSON
          </Button>
        </div>

        <form class="import-form" onsubmit={(event) => void app.preflightImport(event)}>
          <div class="settings-row">
            <div class="settings-row-label">
              <h3>Import conversations</h3>
              <p>Validate an EggUI JSON archive before applying it. Replace mode removes existing conversations.</p>
            </div>
            <label class="btn btn--secondary btn--sm" for="import-file">
              <Upload class="icon-sm" aria-hidden="true" /> Choose file
            </label>
            <input id="import-file" class="sr-only" type="file" accept="application/json,.json" onchange={(event) => app.selectImportFile(event)} />
          </div>
          <div class="import-controls">
            <label class="field">
              <span>Import mode</span>
              <select class="select" bind:value={app.importMode}>
                <option value="merge">Merge, keep existing</option>
                <option value="replace">Replace local conversations</option>
              </select>
            </label>
            <Button variant="secondary" type="submit" disabled={!app.importFile || app.importing}>Validate import</Button>
            {#if app.importBundleDraft}
              <Button variant="primary" type="button" onclick={() => void app.applyImport()} disabled={app.importing}>
                {app.importing ? 'Importing…' : app.importMode === 'replace' ? 'Review and replace' : 'Apply merge import'}
              </Button>
            {/if}
          </div>
          {#if app.importFile}<p class="hint">Selected: {app.importFile.name}</p>{/if}
          {#if app.importPreview}<p class="alert" role="status">{app.importPreview}</p>{/if}
        </form>

        <div class="settings-row">
          <div class="settings-row-label">
            <h3>Local search index</h3>
            <p>Rebuild the SQLite full-text index if local message search looks stale.</p>
          </div>
          <Button variant="secondary" onclick={() => void app.repairSearchIndex()}>Rebuild index</Button>
        </div>
      </section>

      <section class="card settings-section" aria-labelledby="shortcuts-title">
        <h2 id="shortcuts-title">Keyboard shortcuts</h2>
        <ul class="shortcut-list">
          <li><span>Open command palette</span><kbd class="kbd">⌘K / Ctrl K</kbd></li>
          <li><span>Close a dialog or panel</span><kbd class="kbd">Escape</kbd></li>
          <li><span>Send message</span><kbd class="kbd">Enter</kbd></li>
          <li><span>Insert a new line</span><kbd class="kbd">Shift Enter</kbd></li>
        </ul>
      </section>

      <section class="card settings-section" aria-labelledby="about-title">
        <h2 id="about-title">About</h2>
        <p>EggUI is a local-first, single-owner chat workspace. The Rust server serves this compiled browser application on loopback; provider keys remain server-side.</p>
        <p><a href="/third-party-notices.txt" target="_blank" rel="noopener noreferrer">Third-party notices</a></p>
        <div class="settings-row">
          <div class="settings-row-label">
            <h3>Connection status</h3>
            <p>{app.online ? 'The local server is reachable.' : 'The local server is not reachable.'}</p>
          </div>
          <span class="badge" class:badge--success={app.online} class:badge--danger={!app.online}>{app.online ? 'Online' : 'Offline'}</span>
        </div>
      </section>
    </div>
  </div>
</div>

<style>
  .scheduled-settings-actions {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }

  .research-depth-select {
    min-width: 210px;
  }

  .deadline-controls {
    display: flex;
    align-items: flex-end;
    gap: 10px;
    flex-wrap: wrap;
    margin-top: 12px;
  }

  .deadline-controls .field {
    min-width: 190px;
    flex: 1;
  }

  .resolver-domains-field {
    min-width: 320px;
  }

  .research-depth-note {
    margin: 8px 0 0;
  }

  .subagent-settings {
    margin-top: 18px;
  }

  .subagent-model-controls,
  .subagent-concurrency-controls {
    display: flex;
    align-items: flex-end;
    gap: 10px;
    flex-wrap: wrap;
    margin-top: 10px;
  }

  .subagent-model-controls .field {
    flex: 1;
    min-width: 240px;
  }

  .subagent-concurrency-controls .field {
    min-width: 170px;
    flex: 1;
  }

  .subagent-note {
    margin: 8px 0 0;
  }
</style>
