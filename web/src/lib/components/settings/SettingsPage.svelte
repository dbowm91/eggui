<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { Download, Upload } from '@lucide/svelte';
  import type { AttachmentCapabilityValue, CodingNetworkMode } from '../../api';
  import { app } from '../../app-state.svelte';
  import {
    codingDelegationRanges,
    codingDelegationSettingsPatch,
    codingModelGroups,
    codingNetworkModes,
    validateCodingDelegationSettings
  } from '../../coding-delegation';
  import {
    codingWorkspaceSettingRanges,
    codingWorkspaceSettingsPatch,
    validateCodingWorkspaceSettings
  } from '../../coding-workspaces';
  import { scheduledState } from '../../scheduled-state.svelte';
  import { formatBytes } from '../../format';
  import { theme } from '../../theme.svelte';
  import Button from '../ui/Button.svelte';
  import ThemeControl from '../ui/ThemeControl.svelte';
  import BotsSettings from '../bots/BotsSettings.svelte';
  import MemoryManager from './MemoryManager.svelte';
  import ToolsExtensions from './ToolsExtensions.svelte';
  import ToolsSettings from './ToolsSettings.svelte';
  import SearchSettings from './SearchSettings.svelte';
  import ImageGenerationSettings from './ImageGenerationSettings.svelte';
  import ReadAloudSettings from './ReadAloudSettings.svelte';
  import SettingsTabs from './SettingsTabs.svelte';
  import { router } from '../../router.svelte';
  import { settingsTabFor, settingsTabs, type SettingsTabId } from '../../settings-tabs';
  import { toasts } from '../../toasts.svelte';
  import { filterCapabilityRows, shouldShowSectionIndex, visibleCapabilityRows } from './settings-display';

  let sectionItems = $state<Array<{ id: string; label: string }>>([]);
  let customCapabilityKey = $state('');
  let customCapabilityValue = $state<AttachmentCapabilityValue>('images_allowed');
  let capabilityQuery = $state('');
  let capabilityExpanded = $state(false);

  const codingRollbackTarget = $derived.by(() => {
    const versions = app.codingRuntime?.versions ?? [];
    const others = versions.filter(version => version !== app.codingRuntime?.current);
    return others.length ? others[others.length - 1] : '';
  });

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
  const filteredCapabilityRows = $derived(filterCapabilityRows(capabilityRows, capabilityQuery));
  const displayedCapabilityRows = $derived(
    visibleCapabilityRows(filteredCapabilityRows, capabilityQuery, capabilityExpanded)
  );
  const hasCapabilityQuery = $derived(capabilityQuery.trim().length > 0);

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




  // Workspace limits. The draft mirrors the server values until the owner edits it.
  let workspaceTtlDays = $state<number | undefined>(app.codingWorkspaceTtlDays);
  let workspaceMaxWorkspaces = $state<number | undefined>(app.codingMaxWorkspaces);
  let workspaceMaxRunning = $state<number | undefined>(app.codingMaxRunningWorkspaces);
  let workspaceIdleStopMinutes = $state<number | undefined>(app.codingIdleStopMinutes);
  let workspaceCpus = $state<number | undefined>(app.codingWorkspaceCpus);
  let workspaceMemoryMb = $state<number | undefined>(app.codingWorkspaceMemoryMb);
  let workspaceHomeMb = $state<number | undefined>(app.codingWorkspaceHomeMb);

  const workspaceDraft = $derived({
    ttlDays: workspaceTtlDays,
    maxWorkspaces: workspaceMaxWorkspaces,
    maxRunning: workspaceMaxRunning,
    idleStopMinutes: workspaceIdleStopMinutes,
    cpus: workspaceCpus,
    memoryMb: workspaceMemoryMb,
    homeMb: workspaceHomeMb
  });

  const workspaceErrors = $derived(validateCodingWorkspaceSettings(workspaceDraft));
  const workspaceSaving = $derived(app.codingWorkspaceSettingsBusy !== '');

  // CodeGG delegation. The draft mirrors the server values until the owner edits it.
  let codingModel = $state(app.codingModel);
  let codingAgent = $state(app.codingAgent);
  let codingNetworkMode = $state<CodingNetworkMode>(app.codingNetworkMode);
  let codingProxyUrl = $state(app.codingProxyUrl);
  let codingTurnTimeoutSeconds = $state<number | undefined>(app.codingTurnTimeoutSeconds);
  let codingMaxCallsPerRun = $state<number | undefined>(app.codingMaxCallsPerRun);

  const codingDraft = $derived({
    model: codingModel,
    agent: codingAgent,
    networkMode: codingNetworkMode,
    proxyUrl: codingProxyUrl,
    turnTimeoutSeconds: codingTurnTimeoutSeconds,
    maxCallsPerRun: codingMaxCallsPerRun
  });

  const codingErrors = $derived(validateCodingDelegationSettings(codingDraft));
  const codingSaving = $derived(app.codingDelegationSettingsBusy !== '');

  const tab = $derived(settingsTabFor(router.route.name === 'settings' ? router.route.section : null));
  const settingsWriteErrors = $state<Partial<Record<SettingsTabId, string>>>({});
  let pendingSettingsOwner: SettingsTabId | null = null;
  let lastWriteToastId = toasts.items[toasts.items.length - 1]?.id ?? 0;
  let lastActiveTab: SettingsTabId | null = null;

  const tabErrors = $derived.by(() => {
    const errors = { ...settingsWriteErrors };
    const validationMessage = Object.values(workspaceErrors)[0] ?? Object.values(codingErrors)[0];
    if (validationMessage) errors.coding ??= validationMessage;
    return errors;
  });
  const firstSettingsError = $derived.by(() => {
    const owner = settingsTabs.find(candidate => tabErrors[candidate.id]);
    return owner ? { label: owner.label, message: tabErrors[owner.id] ?? '' } : null;
  });

  $effect(() => {
    const active = tab;
    if (lastActiveTab !== null && active !== lastActiveTab) clearSettingsWriteError(active);
    lastActiveTab = active;
  });

  $effect(() => {
    const latest = toasts.items[toasts.items.length - 1];
    if (!latest || latest.id <= lastWriteToastId) return;
    lastWriteToastId = latest.id;
    if (!pendingSettingsOwner) return;
    if (latest.kind === 'error') setSettingsWriteError(pendingSettingsOwner, latest.message);
    else if (latest.kind === 'success') clearSettingsWriteError(pendingSettingsOwner);
    pendingSettingsOwner = null;
  });

  function setSettingsWriteError(owner: SettingsTabId, message: string) {
    settingsWriteErrors[owner] = message;
  }

  function clearSettingsWriteError(owner: SettingsTabId) {
    const errors = { ...settingsWriteErrors };
    delete errors[owner];
    Object.assign(settingsWriteErrors, errors);
    for (const tabId of settingsTabs.map(candidate => candidate.id)) {
      if (!(tabId in errors)) delete settingsWriteErrors[tabId];
    }
  }

  function rememberSettingsWrite(event: Event) {
    if (event.target instanceof Element && event.target.closest('#settings-panel')) {
      pendingSettingsOwner = tab;
    }
  }

  function selectSettingsTab(next: SettingsTabId) {
    router.navigate(next === 'general' ? '/settings' : '/settings/' + next);
  }
  const codingModelChoices = $derived(
    codingModelGroups(app.connections, app.modelsByConnection, codingModel)
  );
  const codingNetworkHint = $derived(
    codingNetworkModes.find(mode => mode.value === codingNetworkMode)?.hint ?? ''
  );
  const codingImageDigest = $derived((app.codingImage?.digest ?? app.codingRuntime?.image_digest ?? '').trim());
  const codingImageReference = $derived((app.codingImage?.reference ?? app.codingRuntime?.image_reference ?? '').trim());
  const codingImagePinned = $derived(
    app.codingImage ? app.codingImage.pinned : Boolean(codingImageDigest)
  );
  const codingHelperVersion = $derived(app.codingRuntime?.helper_version ?? '—');
  const codingKernelVersion = $derived(app.codingRuntime?.kernel_version ?? '—');

  $effect(() => {
    workspaceTtlDays = app.codingWorkspaceTtlDays;
    workspaceMaxWorkspaces = app.codingMaxWorkspaces;
    workspaceMaxRunning = app.codingMaxRunningWorkspaces;
    workspaceIdleStopMinutes = app.codingIdleStopMinutes;
    workspaceCpus = app.codingWorkspaceCpus;
    workspaceMemoryMb = app.codingWorkspaceMemoryMb;
    workspaceHomeMb = app.codingWorkspaceHomeMb;
  });

  $effect(() => {
    codingModel = app.codingModel;
    codingAgent = app.codingAgent;
    codingNetworkMode = app.codingNetworkMode;
    codingProxyUrl = app.codingProxyUrl;
    codingTurnTimeoutSeconds = app.codingTurnTimeoutSeconds;
    codingMaxCallsPerRun = app.codingMaxCallsPerRun;
  });

  async function saveCodingWorkspaceSettings(event: SubmitEvent) {
    event.preventDefault();
    if (workspaceSaving) return;
    if (Object.keys(workspaceErrors).length) return;
    const current = {
      ttlDays: app.codingWorkspaceTtlDays,
      maxWorkspaces: app.codingMaxWorkspaces,
      maxRunning: app.codingMaxRunningWorkspaces,
      idleStopMinutes: app.codingIdleStopMinutes,
      cpus: app.codingWorkspaceCpus,
      memoryMb: app.codingWorkspaceMemoryMb,
      homeMb: app.codingWorkspaceHomeMb
    };
    const patch = codingWorkspaceSettingsPatch(workspaceDraft, current);
    if (!Object.keys(patch).length) return;
    const saved = await app.updateCodingWorkspaceSettings(patch, 'Workspace limits saved.');
    if (saved) clearSettingsWriteError('coding');
    else setSettingsWriteError('coding', 'Workspace limits could not be saved.');
  }

  async function saveCodingDelegationSettings(event: SubmitEvent) {
    event.preventDefault();
    if (codingSaving) return;
    if (Object.keys(codingErrors).length) return;
    const current = {
      model: app.codingModel,
      agent: app.codingAgent,
      networkMode: app.codingNetworkMode,
      proxyUrl: app.codingProxyUrl,
      turnTimeoutSeconds: app.codingTurnTimeoutSeconds,
      maxCallsPerRun: app.codingMaxCallsPerRun
    };
    const patch = codingDelegationSettingsPatch(codingDraft, current);
    if (!Object.keys(patch).length) return;
    const saved = await app.updateCodingDelegationSettings(patch, 'Coding settings saved.');
    if (saved) clearSettingsWriteError('coding');
    else setSettingsWriteError('coding', 'Coding settings could not be saved.');
  }
  function refreshSettingsSections() {
    sectionItems = Array.from(document.querySelectorAll<HTMLHeadingElement>('.settings-section h2[id]'))
      .map(heading => ({ id: heading.id, label: heading.textContent?.trim() ?? '' }))
      .filter(section => section.label.length > 0);
  }

  function jumpToSection(id: string) {
    const heading = document.getElementById(id);
    if (!heading) return;
    heading.scrollIntoView({ behavior: 'smooth', block: 'start' });
    heading.focus({ preventScroll: true });
  }

  $effect(() => {
    const activeTab = tab;
    if (router.route.name !== 'settings') return;
    void tick().then(() => {
      if (router.route.name === 'settings' && tab === activeTab) refreshSettingsSections();
    });
  });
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

  {#if router.route.name === 'settings' && router.route.section === 'tools'}
    <nav class="settings-links" aria-label="Settings sections">
      <a href="#/settings">All settings</a>
    </nav>
  {/if}

  {#if firstSettingsError}
    <p class="alert alert--error settings-write-error" role="alert">{firstSettingsError.label}: {firstSettingsError.message}</p>
  {/if}
  <SettingsTabs tabs={settingsTabs} active={tab} onselect={selectSettingsTab} errors={tabErrors} />
  <div class="settings-body">
  <div id="settings-panel" class="settings-grid settings-panel" role="tabpanel" aria-labelledby={'settings-tab-' + tab} tabindex="0" onchange={rememberSettingsWrite} onsubmit={rememberSettingsWrite} onfocusin={rememberSettingsWrite} onpointerdown={rememberSettingsWrite}>

      {#if tab === 'tools'}
        <section class="card settings-section" aria-labelledby="tool-catalog-title">
          <h2 tabindex="-1" id="tool-catalog-title">Tool catalog</h2>
          <p>
            Every tool the model can be offered. A tool that is off is absent from the run's
            schema and refused if a model still calls it.
          </p>
          <ToolsSettings />
        </section>
        <div class="settings-row" id="settings-row-attachment-file-tools">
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
      <!-- The browser, plugins and MCP blocks move into one
           extensions list, so the tab fits its ceiling. The children are
           moved whole; their headings and regions keep their names. -->
      <ToolsExtensions />


      {/if}
      {#if tab === 'general'}
      <section class="card settings-section" aria-labelledby="appearance-title">
        <h2 tabindex="-1" id="appearance-title">Appearance</h2>
        <p>Choose an appearance theme. Your selection is saved in this browser.</p>
        <div class="settings-row" id="settings-row-theme">
          <div class="settings-row-label">
            <h3>Theme</h3>
            <p>Saved locally in this browser. The current page is using {theme.label}.</p>
          </div>
          <ThemeControl />
        </div>
      </section>

      <ImageGenerationSettings />
      <ReadAloudSettings />

      {/if}
      {#if tab === 'search'}
      <SearchSettings />
      {/if}
      {#if tab === 'memory'}
      <MemoryManager />
      {/if}
      {#if tab === 'bots'}
      <section class="card settings-section" aria-labelledby="bots-title">
        <h2 tabindex="-1" id="bots-title">Bots</h2>
        <p>Bots are named assistants with their own conversation, memory and coding workspace. Up to three can be active at once; retiring keeps everything until you delete it.</p>
        <BotsSettings />
      </section>
      {/if}
      {#if tab === 'coding'}
      <section class="card settings-section" aria-labelledby="coding-title">
        <h2 tabindex="-1" id="coding-title">Coding</h2>
        <p>Coding runs in a local Linux VM on this Mac, started by EggUI's own runtime. Generated code can read files inside its own workspace VM; it cannot read the rest of your machine. Network access is allowed by default.</p>
        <label class="check-row">
          <input
            type="checkbox"
            checked={app.codingEnabled}
            disabled={app.codingBusy === 'coding_enabled'}
            onchange={event => void app.setCodingEnabled((event.currentTarget as HTMLInputElement).checked)}
          />
          <span>Allow coding in chat<span class="hint">The model builds software in a workspace VM. Turning this off hides the coding tool.</span></span>
        </label>
        {#if app.codingRuntime}
          {@const runtime = app.codingRuntime}
          <div class="settings-row" id="settings-row-coding-runtime">
            <div class="settings-row-label">
              <h3>Runtime</h3>
              <p>
                {#if runtime.setup_state === 'unsupported'}
                  This Mac cannot run the coding runtime. It needs macOS 26 on Apple silicon.
                {:else if runtime.setup_state === 'ready'}
                  Ready{runtime.helper_version ? ` · helper ${runtime.helper_version}` : ''}
                {:else if runtime.setup_state === 'updating' || runtime.setup_state === 'verifying'}
                  Setting up the runtime…
                {:else if runtime.setup_state === 'error'}
                  Setup failed
                {:else}
                  Not set up yet
                {/if}
              </p>
            </div>
            <div class="import-controls">
              <Button
                variant="secondary"
                disabled={runtime.setup_state === 'unsupported'
                  || app.codingBusy === 'setup'
                  || runtime.setup_state === 'updating'
                  || runtime.setup_state === 'verifying'}
                onclick={() => void app.setupCodingRuntime()}
              >
                {runtime.setup_state === 'ready' ? 'Verify runtime' : 'Set up runtime'}
              </Button>
              {#if codingRollbackTarget}
                <Button
                  variant="ghost"
                  disabled={app.codingBusy === 'rollback' || runtime.active_helpers > 0}
                  onclick={() => void app.rollbackCodingRuntime(codingRollbackTarget)}
                >
                  Roll back to {codingRollbackTarget}
                </Button>
              {/if}
            </div>
          </div>
          {#if runtime.kernel_version || runtime.initfs_version}
            <p class="hint">
              Kernel {runtime.kernel_version ?? '—'} · initfs {runtime.initfs_version ?? '—'} · {formatBytes(runtime.bytes)} on disk
              {#if runtime.active_helpers > 0}· {runtime.active_helpers} running{/if}
            </p>
          {/if}
          {#if app.codingError || runtime.last_error}
            <p class="error-text" role="alert">{app.codingError || runtime.last_error}</p>
          {/if}
        {/if}

        <div class="settings-subsection coding-workspaces-settings" aria-labelledby="coding-workspaces-title">
          <div class="settings-row" id="settings-row-coding-workspaces">
            <div class="settings-row-label">
              <h3 id="coding-workspaces-title">Workspaces</h3>
              <p>
                Each workspace is its own local Linux VM with a private home image. EggUI allocates it under its
                data directory; you never choose a path, and the API never returns one.
              </p>
            </div>
            <div class="import-controls">
              <Button
                variant="secondary"
                onclick={(event) => app.openCodingWorkspaceManager(event.currentTarget as HTMLElement)}
              >
                Manage workspaces
              </Button>
            </div>
          </div>

          <form class="deadline-controls" onsubmit={(event) => void saveCodingWorkspaceSettings(event)} novalidate>
            <label class="field">
              <span>Workspace lifetime (days)</span>
              <input
                class="input"
                type="number"
                min={codingWorkspaceSettingRanges.ttlDays.min}
                max={codingWorkspaceSettingRanges.ttlDays.max}
                step="1"
                inputmode="numeric"
                bind:value={workspaceTtlDays}
                disabled={workspaceSaving}
                aria-invalid={Boolean(workspaceErrors.ttlDays)}
                aria-describedby="coding-workspace-ttl-help"
              />
              <span class="hint" class:is-error={Boolean(workspaceErrors.ttlDays)} id="coding-workspace-ttl-help">
                {workspaceErrors.ttlDays ?? '0–3650 days. 0 never prunes a workspace; deletion is manual.'}
              </span>
            </label>
            <label class="field">
              <span>Maximum workspaces</span>
              <input
                class="input"
                type="number"
                min={codingWorkspaceSettingRanges.maxWorkspaces.min}
                max={codingWorkspaceSettingRanges.maxWorkspaces.max}
                step="1"
                inputmode="numeric"
                bind:value={workspaceMaxWorkspaces}
                disabled={workspaceSaving}
                aria-invalid={Boolean(workspaceErrors.maxWorkspaces)}
                aria-describedby="coding-workspace-max-help"
              />
              <span class="hint" class:is-error={Boolean(workspaceErrors.maxWorkspaces)} id="coding-workspace-max-help">
                {workspaceErrors.maxWorkspaces ?? '1–32 live workspaces. Create is refused above the limit.'}
              </span>
            </label>
            <label class="field">
              <span>Maximum running VMs</span>
              <input
                class="input"
                type="number"
                min={codingWorkspaceSettingRanges.maxRunning.min}
                max={codingWorkspaceSettingRanges.maxRunning.max}
                step="1"
                inputmode="numeric"
                bind:value={workspaceMaxRunning}
                disabled={workspaceSaving}
                aria-invalid={Boolean(workspaceErrors.maxRunning)}
                aria-describedby="coding-workspace-running-help"
              />
              <span class="hint" class:is-error={Boolean(workspaceErrors.maxRunning)} id="coding-workspace-running-help">
                {workspaceErrors.maxRunning ?? '1–8 at once, one VM per running workspace. Starting another stops the least recently used idle VM.'}
              </span>
            </label>
            <label class="field">
              <span>Idle stop (minutes)</span>
              <input
                class="input"
                type="number"
                min={codingWorkspaceSettingRanges.idleStopMinutes.min}
                max={codingWorkspaceSettingRanges.idleStopMinutes.max}
                step="1"
                inputmode="numeric"
                bind:value={workspaceIdleStopMinutes}
                disabled={workspaceSaving}
                aria-invalid={Boolean(workspaceErrors.idleStopMinutes)}
                aria-describedby="coding-workspace-idle-help"
              />
              <span class="hint" class:is-error={Boolean(workspaceErrors.idleStopMinutes)} id="coding-workspace-idle-help">
                {workspaceErrors.idleStopMinutes ?? '0–240 minutes. 0 never stops an idle VM; files are always kept.'}
              </span>
            </label>
            <label class="field">
              <span>CPUs per workspace</span>
              <input
                class="input"
                type="number"
                min={codingWorkspaceSettingRanges.cpus.min}
                max={codingWorkspaceSettingRanges.cpus.max}
                step="1"
                inputmode="numeric"
                bind:value={workspaceCpus}
                disabled={workspaceSaving}
                aria-invalid={Boolean(workspaceErrors.cpus)}
                aria-describedby="coding-workspace-cpus-help"
              />
              <span class="hint" class:is-error={Boolean(workspaceErrors.cpus)} id="coding-workspace-cpus-help">
                {workspaceErrors.cpus ?? '1–16 virtual CPUs for each workspace VM.'}
              </span>
            </label>
            <label class="field">
              <span>Memory (MiB)</span>
              <input
                class="input"
                type="number"
                min={codingWorkspaceSettingRanges.memoryMb.min}
                max={codingWorkspaceSettingRanges.memoryMb.max}
                step={codingWorkspaceSettingRanges.memoryMb.step}
                inputmode="numeric"
                bind:value={workspaceMemoryMb}
                disabled={workspaceSaving}
                aria-invalid={Boolean(workspaceErrors.memoryMb)}
                aria-describedby="coding-workspace-memory-help"
              />
              <span class="hint" class:is-error={Boolean(workspaceErrors.memoryMb)} id="coding-workspace-memory-help">
                {workspaceErrors.memoryMb ?? '1024–65536 MiB in steps of 256.'}
              </span>
            </label>
            <label class="field">
              <span>Home image (MiB)</span>
              <input
                class="input"
                type="number"
                min={codingWorkspaceSettingRanges.homeMb.min}
                max={codingWorkspaceSettingRanges.homeMb.max}
                step={codingWorkspaceSettingRanges.homeMb.step}
                inputmode="numeric"
                bind:value={workspaceHomeMb}
                disabled={workspaceSaving}
                aria-invalid={Boolean(workspaceErrors.homeMb)}
                aria-describedby="coding-workspace-home-help"
              />
              <span class="hint" class:is-error={Boolean(workspaceErrors.homeMb)} id="coding-workspace-home-help">
                {workspaceErrors.homeMb ?? '512–65536 MiB in steps of 256. The home is created on first start.'}
              </span>
            </label>
            <Button variant="secondary" type="submit" class="deadline-submit" disabled={workspaceSaving}>
              {workspaceSaving ? 'Saving…' : 'Save workspace limits'}
            </Button>
          </form>

          <p class="hint" id="coding-workspace-disclosure">
            Coding runs in a local Linux VM. Network is allowed unless you change it in the coding settings. Generated code can read files inside its own VM.
          </p>
        </div>

        <div class="settings-subsection coding-delegation-settings" aria-labelledby="coding-delegation-title">
          <div class="settings-row" id="settings-row-coding-agent-network">
            <div class="settings-row-label">
              <h3 id="coding-delegation-title">Agent and network</h3>
              <p>
                The model CodeGG uses inside the workspace VM and how the VM reaches the network. Changes apply to
                the next coding call; a network mode change stops and restarts the workspace VM.
              </p>
            </div>
          </div>

          <form class="coding-delegation-form" onsubmit={(event) => void saveCodingDelegationSettings(event)} novalidate>
            <label class="field coding-model-field">
              <span>Coding model</span>
              <select
                class="select"
                bind:value={codingModel}
                disabled={codingSaving}
                aria-describedby="coding-model-help"
              >
                <option value="">Same as chat</option>
                {#each codingModelChoices as group (group.connectionId)}
                  <optgroup label={group.connectionName}>
                    {#each group.options as option (option.value)}
                      <option value={option.value}>{option.label}</option>
                    {/each}
                  </optgroup>
                {/each}
              </select>
              <span class="hint" class:is-error={Boolean(codingErrors.model)} id="coding-model-help">
                {codingErrors.model ?? (codingModelChoices.length
                  ? 'A connection-scoped model ID. Same as chat uses this conversation’s model.'
                  : 'Discover a connection’s models in the chat model picker to list them here. Same as chat uses this conversation’s model.')}
              </span>
            </label>

            <div class="settings-row coding-network-row" id="settings-row-coding-network">
              <div class="settings-row-label">
                <h3>Network</h3>
                <p id="coding-network-help">{codingNetworkHint}</p>
              </div>
              <div class="segmented" role="group" aria-label="Coding network mode" aria-describedby="coding-network-help">
                {#each codingNetworkModes as mode (mode.value)}
                  <button
                    type="button"
                    aria-pressed={codingNetworkMode === mode.value}
                    disabled={codingSaving}
                    onclick={() => (codingNetworkMode = mode.value)}
                  >
                    {mode.label}
                  </button>
                {/each}
              </div>
            </div>

            {#if codingNetworkMode === 'proxy'}
              <label class="field coding-proxy-field">
                <span>Proxy URL</span>
                <input
                  class="input"
                  type="url"
                  maxlength="2000"
                  placeholder="https://proxy.example:8443"
                  bind:value={codingProxyUrl}
                  disabled={codingSaving}
                  aria-invalid={Boolean(codingErrors.proxyUrl)}
                  aria-describedby="coding-proxy-help"
                />
                <span class="hint" class:is-error={Boolean(codingErrors.proxyUrl)} id="coding-proxy-help">
                  {codingErrors.proxyUrl ?? 'https for a remote proxy; http only for localhost or a loopback address. Credentials are not allowed in the URL.'}
                </span>
              </label>
            {:else if codingErrors.proxyUrl}
              <p class="hint is-error" role="alert">{codingErrors.proxyUrl} Clear it or choose Proxy.</p>
            {/if}

            <div class="coding-number-row">
              <label class="field">
                <span>Turn timeout (seconds)</span>
                <input
                  class="input"
                  type="number"
                  min={codingDelegationRanges.turnTimeoutSeconds.min}
                  max={codingDelegationRanges.turnTimeoutSeconds.max}
                  step="1"
                  inputmode="numeric"
                  bind:value={codingTurnTimeoutSeconds}
                  disabled={codingSaving}
                  aria-invalid={Boolean(codingErrors.turnTimeoutSeconds)}
                  aria-describedby="coding-timeout-help"
                />
                <span class="hint" class:is-error={Boolean(codingErrors.turnTimeoutSeconds)} id="coding-timeout-help">
                  {codingErrors.turnTimeoutSeconds ?? '60–3600 seconds for one coding turn. The default is 1800.'}
                </span>
              </label>
              <label class="field">
                <span>Maximum calls per run</span>
                <input
                  class="input"
                  type="number"
                  min={codingDelegationRanges.maxCallsPerRun.min}
                  max={codingDelegationRanges.maxCallsPerRun.max}
                  step="1"
                  inputmode="numeric"
                  bind:value={codingMaxCallsPerRun}
                  disabled={codingSaving}
                  aria-invalid={Boolean(codingErrors.maxCallsPerRun)}
                  aria-describedby="coding-calls-help"
                />
                <span class="hint" class:is-error={Boolean(codingErrors.maxCallsPerRun)} id="coding-calls-help">
                  {codingErrors.maxCallsPerRun ?? '1–5 coding calls per chat or scheduled run. The default is 3.'}
                </span>
              </label>
            </div>

            <details class="coding-advanced">
              <summary>Advanced</summary>
              <div class="coding-advanced-body">
                <label class="field">
                  <span>Coding agent</span>
                  <input
                    class="input"
                    type="text"
                    maxlength="64"
                    placeholder="build"
                    bind:value={codingAgent}
                    disabled={codingSaving}
                    aria-invalid={Boolean(codingErrors.agent)}
                    aria-describedby="coding-agent-help"
                  />
                  <span class="hint" class:is-error={Boolean(codingErrors.agent)} id="coding-agent-help">
                    {codingErrors.agent ?? 'The CodeGG agent name. The default is build.'}
                  </span>
                </label>

                <div class="settings-row coding-image-row" id="settings-row-coding-image">
                  <div class="settings-row-label">
                    <h4>Coding image</h4>
                    <p>
                      {#if codingImageDigest}
                        <code>{codingImageDigest}</code>
                        {#if codingImageReference}<span class="hint"> · {codingImageReference}</span>{/if}
                        {#if !codingImagePinned}<span class="badge">Not pinned</span>{/if}
                      {:else}
                        <span class="badge">Not pinned</span>
                        No coding image digest is installed or pinned yet.
                      {/if}
                    </p>
                    <p class="hint">Helper {codingHelperVersion} · Kernel {codingKernelVersion}</p>
                  </div>
                </div>
              </div>
            </details>

            <div class="coding-delegation-actions">
              <Button variant="secondary" type="submit" disabled={codingSaving}>
                {codingSaving ? 'Saving…' : 'Save coding settings'}
              </Button>
            </div>
          </form>

          <p class="hint coding-delegation-disclosure">
            Provider keys are available inside the workspace VM only; they are not shown in chat, activity, tool
            results or logs. Network access is allowed by default. Choosing Offline prevents package installation.
          </p>
        </div>
      </section>


      {/if}
      {#if tab === 'data'}
      <section class="card settings-section" aria-labelledby="attachments-title">
        <h2 tabindex="-1" id="attachments-title">Attachments</h2>
        <p>Image sending is resolved per connection and model. Provider metadata and <code>EGGUI_VISION_MODELS</code> are used when present; an override here wins. Unknown blocks image attachment rather than failing after upload.</p>
        <label class="field capability-filter">
          <span>Filter capabilities</span>
          <input
            class="input"
            type="search"
            bind:value={capabilityQuery}
            placeholder="Model, connection, capability, source or override"
            aria-describedby="capability-filter-count"
          />
        </label>
        <p class="hint" id="capability-filter-count">
          Showing {displayedCapabilityRows.length} of {filteredCapabilityRows.length} matching capabilities ({capabilityRows.length} total).
        </p>
        {#each displayedCapabilityRows as row (row.key)}
          <div class="settings-row" id={'settings-row-attachment-capability-' + row.key}>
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
        {:else if hasCapabilityQuery && !filteredCapabilityRows.length}
          <p class="hint">No matching capabilities found.</p>
        {/if}
        {#if !hasCapabilityQuery && capabilityRows.length > 6}
          <div class="capability-list-actions">
            {#if capabilityExpanded}
              <Button variant="secondary" type="button" onclick={() => capabilityExpanded = false}>Show fewer</Button>
            {:else}
              <Button variant="secondary" type="button" onclick={() => capabilityExpanded = true}>Show all {capabilityRows.length}</Button>
            {/if}
          </div>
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
        <h2 tabindex="-1" id="storage-title">Storage</h2>
        <p>Files live outside the web root in the local data directory. A message can include eight files; each file is limited to 25 MiB.</p>
        {#if app.attachmentStorage}
          <div class="settings-row" id="settings-row-attachment-storage">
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


      <section class="card settings-section" aria-labelledby="data-title">
        <h2 tabindex="-1" id="data-title">Local data</h2>
        <p>Conversations, runs, drafts, and attachments live in the local EggUI data directory. Provider configuration is excluded from exports.</p>
        <div class="settings-row" id="settings-row-local-data-export">
          <div class="settings-row-label">
            <h3>Export conversations</h3>
            <p>Download a checksummed JSON archive of conversation and run history.</p>
            <p>Newer bundles also carry the agent tree: root bots, leads and subagents with their budgets, task groups, work items, agent messages, notes, blackboard entries and memory. Capability grants, approvals, usage and wakes stay on this machine. Every imported agent is restored paused, so nothing runs until you resume it.</p>
          </div>
          <Button variant="secondary" onclick={() => void app.downloadExport()}>
            <Download class="icon-sm" aria-hidden="true" /> Export JSON
          </Button>
        </div>

        <form class="import-form" onsubmit={(event) => void app.preflightImport(event)}>
          <div class="settings-row" id="settings-row-local-data-import">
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
              <select
                class="select"
                value={app.importMode}
                disabled={app.importing}
                onchange={(event) => app.setImportMode((event.currentTarget as HTMLSelectElement).value as 'merge' | 'replace')}
              >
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

        <div class="settings-row" id="settings-row-local-data-index">
          <div class="settings-row-label">
            <h3>Local search index</h3>
            <p>Rebuild the SQLite full-text index if local message search looks stale.</p>
          </div>
          <Button variant="secondary" onclick={() => void app.repairSearchIndex()}>Rebuild index</Button>
        </div>
      </section>


      <section class="card settings-section" aria-labelledby="scheduled-title">
        <h2 tabindex="-1" id="scheduled-title">Scheduled tasks</h2>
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
        <label class="check-row">
          <input
            type="checkbox"
            checked={app.spaceRefreshEnabled}
            disabled={app.scheduledSettingsBusy === 'space_refresh_enabled'}
            onchange={event => void app.updateScheduledSettings(
              { space_refresh_enabled: (event.currentTarget as HTMLInputElement).checked },
              (event.currentTarget as HTMLInputElement).checked ? 'Scheduled page refresh enabled.' : 'Scheduled page refresh turned off.'
            )}
          />
          <span>Allow scheduled page refresh<span class="hint">The global switch for Space pages. While it is off a scheduled refresh is skipped; 'Refresh now' on a page always works.</span></span>
        </label>
        <div class="settings-row" id="settings-row-scheduled-timezone">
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
        <div class="settings-row" id="settings-row-scheduled-notifications">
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


      {/if}
            {#if tab === 'general'}
      <section class="card settings-section" aria-labelledby="shortcuts-title">
        <h2 tabindex="-1" id="shortcuts-title">Keyboard shortcuts</h2>
        <ul class="shortcut-list">
          <li><span>Open command palette</span><kbd class="kbd">⌘K / Ctrl K</kbd></li>
          <li><span>Close a dialog or panel</span><kbd class="kbd">Escape</kbd></li>
          <li><span>Send message</span><kbd class="kbd">Enter</kbd></li>
          <li><span>Insert a new line</span><kbd class="kbd">Shift Enter</kbd></li>
        </ul>
      </section>


      <section class="card settings-section" aria-labelledby="about-title">
        <h2 tabindex="-1" id="about-title">About</h2>
        <p>EggUI is a local-first, single-owner chat workspace. The Rust server serves this compiled browser application on loopback; provider keys remain server-side.</p>
        <p><a href="/third-party-notices.txt" target="_blank" rel="noopener noreferrer">Third-party notices</a></p>
        <div class="settings-row" id="settings-row-connection-status">
          <div class="settings-row-label">
            <h3>Connection status</h3>
            <p>{app.online ? 'The local server is reachable.' : 'The local server is not reachable.'}</p>
          </div>
          <span class="badge" class:badge--success={app.online} class:badge--danger={!app.online}>{app.online ? 'Online' : 'Offline'}</span>
        </div>
      </section>
      {/if}
  </div>
  {#if shouldShowSectionIndex(sectionItems.length)}
    <nav class="settings-index" aria-label="Jump to a settings section">
      {#each sectionItems as section (section.id)}
        <button type="button" onclick={() => jumpToSection(section.id)}>{section.label}</button>
      {/each}
    </nav>
  {/if}
  </div>
  </div>
</div>

<style>
  .settings-body {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .settings-body > .settings-index {
    order: -1;
  }

  .settings-links {
    display: flex;
    gap: 12px;
    align-items: center;
    margin-bottom: 12px;
  }

  .settings-links a {
    color: var(--accent-text);
    font-size: var(--fs-base);
    font-weight: 600;
  }

  .settings-index {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin: 0 0 12px;
    padding: 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--surface);
  }

  .settings-index button {
    padding: 6px 9px;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--muted);
    cursor: pointer;
  }

  .settings-index button:hover,
  .settings-index button:focus-visible {
    border-color: var(--border-strong);
    color: var(--text);
  }

  :global(.settings-section h2[tabindex='-1']:focus-visible) {
    outline: 2px solid var(--focus);
    outline-offset: 4px;
    border-radius: 2px;
  }

  .scheduled-settings-actions {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }

  .deadline-controls {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    flex-wrap: wrap;
    margin-top: 12px;
  }

  .deadline-controls .field {
    min-width: min(190px, 100%);
    max-width: 100%;
    flex: 1;
  }

  .deadline-controls :global(.deadline-submit) {
    align-self: flex-end;
  }

  .capability-filter {
    margin-top: 12px;
  }

  .capability-list-actions {
    margin: 8px 0 12px;
  }

  .coding-workspaces-settings {
    margin-top: 18px;
  }

  .coding-workspaces-settings .field {
    min-width: min(170px, 100%);
    max-width: 100%;
    flex: 1 1 170px;
  }

  .coding-workspaces-settings .field > span.is-error {
    color: var(--danger);
  }

  .coding-workspaces-settings > p {
    margin: 12px 0 0;
  }

  .coding-delegation-form > * {
    min-width: 0;
  }

  .coding-delegation-form {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    min-width: 0;
    gap: 12px;
    margin-top: 12px;
  }

  .coding-model-field {
    min-width: 0;
    max-width: min(460px, 100%);
  }

  .coding-network-row {
    align-items: center;
  }

  .coding-proxy-field {
    min-width: 0;
    max-width: min(460px, 100%);
  }

  .coding-number-row {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(210px, 100%), 1fr));
    min-width: 0;
    gap: 12px;
  }

  .coding-number-row .field {
    min-width: 0;
    max-width: 100%;
  }

  .coding-advanced {
    border: 1px dashed var(--border);
    border-radius: var(--radius-md);
    padding: 6px 10px;
  }

  .coding-advanced summary {
    color: var(--muted);
    font-size: var(--fs-md);
    font-weight: 650;
    cursor: pointer;
  }

  .coding-advanced summary:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: 2px;
    border-radius: 4px;
  }

  .coding-advanced-body {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    min-width: 0;
    gap: 10px;
    margin-top: 8px;
  }

  .coding-advanced-body > * {
    min-width: 0;
  }

  .coding-advanced-body .field {
    min-width: 0;
    max-width: min(460px, 100%);
  }

  .coding-image-row {
    min-width: 0;
    flex-wrap: wrap;
    margin-top: 0;
  }

  .coding-image-row > * {
    min-width: 0;
    max-width: 100%;
  }

  .coding-image-row code {
    overflow-wrap: anywhere;
    word-break: break-word;
  }

  .coding-image-row h4 {
    margin: 0;
    font-size: var(--fs-base);
  }

  .coding-delegation-actions {
    display: flex;
    justify-content: flex-start;
  }

  .coding-delegation-disclosure {
    margin: 12px 0 0;
  }
</style>
