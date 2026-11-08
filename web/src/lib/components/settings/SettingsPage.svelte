<script lang="ts">
  import { Download, Globe2, Upload } from '@lucide/svelte';
  import { app } from '../../app-state.svelte';
  import { theme } from '../../theme.svelte';
  import Button from '../ui/Button.svelte';
  import ThemeControl from '../ui/ThemeControl.svelte';
  import MemoryManager from './MemoryManager.svelte';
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
      </section>

      <MemoryManager />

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
