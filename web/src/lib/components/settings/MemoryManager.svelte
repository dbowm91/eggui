<script lang="ts">
  import { onDestroy } from 'svelte';
  import { Brain, Database, FolderOpen, Pencil, Pin, PinOff, Plus, RefreshCw, Search, ShieldAlert, Trash2 } from '@lucide/svelte';
  import type { Folder, MemoryItem, MemoryMode } from '../../api';
  import { app } from '../../app-state.svelte';
  import { formatAbsoluteTimestamp } from '../../format';
  import {
    automaticCaptureDescription,
    hasVerbatimEvidence,
    memoryEvidenceBadge,
    memoryJobStateLabels,
    memoryJobStateOrder,
    memoryKindLabels,
    memoryListLimit,
    memoryMaintenanceStateLabel,
    memoryModeChangeNote,
    memoryModeExplanations,
    memoryModeLabels,
    memoryModeOptions,
    memoryOriginLabels,
    memoryScopeLabels,
    memorySupersededLabel,
    sensitiveAutoCaptureWarning,
    summarizeMemoryJobs,
    unverifiedEvidenceNote,
    verbatimEvidenceNote,
    type ProjectMemoryCount
  } from '../../memory';
  import Button from '../ui/Button.svelte';
  import ProjectIcon from '../layout/ProjectIcon.svelte';

  const counts = $derived(app.memoryCounts);
  const jobSummary = $derived(summarizeMemoryJobs(app.memoryStatus?.jobs));
  const memoryHealth = $derived(app.memoryStatus?.health);
  const projectCounts = $derived(new Map(app.folders.map(folder => [folder.id, app.projectMemoryCount(folder.id)])));
  const filtering = $derived(
    Boolean(app.memoryQuery.trim()) || app.memoryScopeFilter !== 'all' || app.memoryStatusFilter !== 'active'
  );
  const automaticCaptureInactive = $derived(!app.memoryEnabled || !app.memoryAutoCapture);
  const maintenance = $derived(app.memoryMaintenanceForTarget);
  const maintenanceState = $derived(memoryMaintenanceStateLabel(maintenance));
  const maintenanceTargetLabel = $derived(
    app.memoryConsolidateTarget === 'global'
      ? 'global memory'
      : `memory in “${app.memoryFolderName(app.memoryConsolidateTarget)}”`
  );

  const maintenanceStates: Array<'queued' | 'running' | 'failed' | 'done'> = [
    'queued',
    'running',
    'failed',
    'done'
  ];

  let searchTimer: ReturnType<typeof setTimeout> | undefined;
  let loadRequested = false;

  $effect(() => {
    if (!app.online || loadRequested) return;
    loadRequested = true;
    void app.loadMemories();
    void app.loadMemoryStatus();
    void app.loadMemorySummaries();
  });

  onDestroy(() => {
    if (searchTimer) clearTimeout(searchTimer);
  });

  function scheduleSearch() {
    if (searchTimer) clearTimeout(searchTimer);
    searchTimer = setTimeout(() => { void app.loadMemories(); }, 250);
  }

  function searchNow(event: SubmitEvent) {
    event.preventDefault();
    if (searchTimer) clearTimeout(searchTimer);
    void app.loadMemories();
  }

  function scopeName(item: MemoryItem): string {
    return item.scope === 'project' ? app.memoryFolderName(item.folder_id) : memoryScopeLabels.global;
  }

  function dateLabel(ms: number): string {
    return new Date(ms).toLocaleDateString(undefined, { year: 'numeric', month: 'short', day: 'numeric' });
  }

  function clearTargetLabel(): string {
    return app.memoryClearTarget === 'global'
      ? 'global memory'
      : `memory in “${app.memoryFolderName(app.memoryClearTarget)}”`;
  }

  function projectCount(folderId: string): ProjectMemoryCount {
    return projectCounts.get(folderId) ?? { active: 0, superseded: 0, total: 0 };
  }

  function projectCountLabel(folderId: string): string {
    const count = projectCount(folderId);
    if (!count.total) return 'No project memories in the loaded list.';
    return `${count.active} active${count.superseded ? ` · ${count.superseded} superseded` : ''} in the loaded list.`;
  }

  function changeMode(folder: Folder, event: Event) {
    const mode = (event.currentTarget as HTMLSelectElement).value as MemoryMode;
    void app.updateFolderMemoryMode(folder.id, mode);
  }

  function changeMaintenanceTarget(event: Event) {
    void app.selectMemoryConsolidateTarget((event.currentTarget as HTMLSelectElement).value);
    void app.loadMemorySummaries();
  }

  function lastCompletedLabel(ms: number | null | undefined): string {
    return ms ? formatAbsoluteTimestamp(ms) : 'Never';
  }

  function rejectionLabel(count: number | null | undefined): string {
    if (!count) return '';
    return count === 1 ? '1 rejected update' : `${count} rejected updates`;
  }

  function maintenanceCount(
    state: 'queued' | 'running' | 'done' | 'failed' | 'cancelled'
  ): number {
    if (!maintenance) return 0;
    if (state === 'cancelled') return 0;
    return maintenance[state];
  }

  function moveToCold(id: string) {
    void app.changeMemoryLifecycle(id, { cold: true });
  }

  function warmMemory(id: string) {
    void app.changeMemoryLifecycle(id, { cold: false });
  }

  function restoreMemory(id: string) {
    void app.changeMemoryLifecycle(id, { restore: true });
  }

  function healthTimestamp(ms: number | null | undefined): string {
    return typeof ms === 'number' && ms > 0 ? formatAbsoluteTimestamp(ms) : 'None';
  }

  function maintenanceRunCounts(counts: Record<string, number>): string {
    return Object.entries(counts).map(([key, value]) => `${key.replace(/_/g, ' ')} ${value}`).join(' · ') || 'No count details.';
  }
</script>

<section class="card settings-section" aria-labelledby="memory-title">
  <h2 tabindex="-1" id="memory-title">Memory</h2>
  <p>
    Memories are reference notes EggUI keeps to improve continuity across chats. You can add items manually.
    {#if app.memoryEnabled && app.memoryAutoCapture}
      Automatic capture can also learn durable facts from eligible chats after they go idle.
    {:else}
      Automatic capture is currently off, so only items you add or explicitly remember are stored.
    {/if}
    Memories stay in the local data directory and may be included as reference context in eligible chats.
  </p>

  <div class="settings-row" id="settings-row-memory-enabled">
    <div class="settings-row-label">
      <h3>Memory in chats</h3>
      <p>
        {app.memoryEnabled
          ? 'On. Eligible memories may be retrieved for the next response. You can pause and resume at any time.'
          : 'Paused. Existing memories are kept, but none are retrieved or added until you resume. Automatic capture is also paused.'}
      </p>
    </div>
    <label class="check-row">
      <input
        type="checkbox"
        aria-label="Memory in chats"
        checked={app.memoryEnabled}
        disabled={app.memorySettingBusy}
        onchange={(event) => void app.setMemoryEnabled(event)}
      />
      <span>{app.memorySettingBusy ? 'Saving…' : app.memoryEnabled ? 'On' : 'Off'}</span>
    </label>
  </div>

  {#if !app.memoryEnabled}
    <p class="alert alert--warning" role="status">
      Memory is paused. Existing items remain visible and can still be deleted, but you cannot add, edit, or pin until memory is resumed.
    </p>
  {/if}

  <p class="hint" role="note">
    Incognito chats stay in your history, search, exports, and backups. Tools, attachments, and deep-research
    artifacts still work. Only memory reads, writes, and automatic capture are turned off.
  </p>

  <div class="settings-subsection" aria-labelledby="memory-capture-title">
    <div class="settings-row" id="settings-row-memory-capture">
      <div class="settings-row-label">
        <h3 id="memory-capture-title">Automatic capture</h3>
        <p>{automaticCaptureDescription}</p>
      </div>
      <label class="check-row">
        <input
          type="checkbox"
          aria-label="Automatic memory capture"
          checked={app.memoryAutoCapture}
          disabled={app.memoryAutoCaptureBusy || !app.memoryEnabled}
          onchange={(event) => void app.setMemoryAutoCapture(event)}
        />
        <span>
          {app.memoryAutoCaptureBusy
            ? 'Saving…'
            : !app.memoryEnabled
              ? 'Paused with memory'
              : app.memoryAutoCapture ? 'On' : 'Off'}
        </span>
      </label>
    </div>

    {#if !app.memoryEnabled}
      <p class="hint">Automatic capture resumes only after memory is resumed above.</p>
    {:else if !app.memoryAutoCapture}
      <p class="alert alert--warning" role="status">
        Automatic capture is off. EggUI will not learn new memories from chats until you turn it back on.
      </p>
    {/if}

    <div class="settings-row" id="settings-row-memory-sensitive-capture">
      <div class="settings-row-label">
        <h3>Sensitive-topic capture</h3>
        <p>
          Off by default and opt-in only. When on, automatic capture may store health, financial, relationship,
          or belief details. Credentials, passwords, API keys, and private keys are still refused.
        </p>
      </div>
      <label class="check-row">
        <input
          type="checkbox"
          aria-label="Sensitive-topic automatic capture"
          checked={app.memorySensitiveAutoCapture}
          disabled={app.memorySensitiveAutoCaptureBusy || automaticCaptureInactive}
          onchange={(event) => void app.setMemorySensitiveAutoCapture(event)}
        />
        <span>
          {app.memorySensitiveAutoCaptureBusy
            ? 'Saving…'
            : automaticCaptureInactive
              ? 'Requires automatic capture'
              : app.memorySensitiveAutoCapture ? 'On' : 'Off'}
        </span>
      </label>
    </div>

    {#if app.memorySensitiveAutoCapture}
      <p class="alert alert--warning" role="note">
        <ShieldAlert class="icon-sm" aria-hidden="true" />
        {sensitiveAutoCaptureWarning}
      </p>
    {:else}
      <p class="hint">
        Sensitive-topic automatic capture is off. Automatic capture skips items it flags as health, financial,
        relationship, or belief topics; credentials are always refused.
      </p>
    {/if}
  </div>

  <div class="settings-subsection memory-status-panel" aria-labelledby="memory-status-title">
    <div class="settings-row" id="settings-row-memory-extraction-status">
      <div class="settings-row-label">
        <h3 id="memory-status-title">Last extraction status</h3>
        <p>{jobSummary.headline}</p>
      </div>
      <Button
        variant="secondary"
        size="sm"
        disabled={app.memoryStatusLoading}
        onclick={() => void app.refreshMemoryStatus()}
      >
        <RefreshCw class="icon-sm {app.memoryStatusLoading ? 'memory-spin' : ''}" aria-hidden="true" />
        {app.memoryStatusLoading ? 'Refreshing…' : 'Refresh status'}
      </Button>
    </div>

    {#if automaticCaptureInactive}
      <p class="hint">
        Automatic capture is currently off. The job counts and item totals below are historical.
      </p>
    {/if}

    {#if app.memoryStatusError}
      <p class="alert alert--error" role="alert">{app.memoryStatusError}</p>
      <div class="inline-actions">
        <Button variant="secondary" size="sm" onclick={() => void app.loadMemoryStatus()}>Try again</Button>
      </div>
    {:else if app.memoryStatus}
      <div class="memory-status-badges" role="list" aria-label="Automatic capture job counts">
        {#each memoryJobStateOrder as state (state)}
          <span
            class="badge"
            class:badge--warning={state === 'failed' && jobSummary.counts.failed > 0}
            class:badge--accent={state === 'running' && jobSummary.counts.running > 0}
            class:badge--success={state === 'done' && jobSummary.counts.done > 0}
            role="listitem"
          >
            {memoryJobStateLabels[state]} {jobSummary.counts[state]}
          </span>
        {/each}
      </div>
      <p class="hint">
        {app.memoryStatus.global_items} global · {app.memoryStatus.project_items} project items in the local store.
      </p>
      {#if jobSummary.failureNote}
        <p class="hint" role="note">{jobSummary.failureNote}</p>
      {/if}
    {:else if app.memoryStatusLoading}
      <p class="hint" role="status">Loading extraction status…</p>
    {:else}
      <p class="hint">Extraction status has not loaded yet. Use “Refresh status” to try again.</p>
    {/if}
  </div>

  <div class="settings-subsection memory-health-panel" aria-labelledby="memory-health-heading">
    <div class="settings-row">
      <div class="settings-row-label">
        <h3 id="memory-health-heading">Memory health</h3>
        <p>Health counts are labeled with the returned scope; unfiltered legacy responses are shown as global.</p>
      </div>
      <Button
        variant="secondary"
        size="sm"
        disabled={app.memoryStatusLoading}
        onclick={() => void app.loadMemoryStatus()}
      >
        <RefreshCw class="icon-sm {app.memoryStatusLoading ? 'memory-spin' : ''}" aria-hidden="true" />
        {app.memoryStatusLoading ? 'Refreshing…' : 'Refresh health'}
      </Button>
    </div>

    {#if app.memoryStatusLoading}
      <p class="hint" role="status">Loading Memory health…</p>
    {:else if app.memoryStatusError}
      <p class="alert alert--error" role="alert">{app.memoryStatusError}</p>
    {:else if memoryHealth}
      <p class="hint">Scope: {app.memoryHealthScopeLabel}</p>
      <div class="memory-health-counts" role="list" aria-label="Memory health counts">
        <span class="badge" role="listitem">Active {memoryHealth.status_counts?.active ?? 0}</span>
        <span class="badge" role="listitem">Cold {memoryHealth.status_counts?.cold ?? 0}</span>
        <span class="badge" role="listitem">Superseded {memoryHealth.status_counts?.superseded ?? 0}</span>
        <span class="badge" role="listitem">Quarantined {memoryHealth.status_counts?.quarantined ?? 0}</span>
      </div>
      <p class="hint">
        Artifacts: {memoryHealth.artifact_counts?.facts ?? 0} facts · {memoryHealth.artifact_counts?.episodes ?? 0} episodes · {memoryHealth.artifact_counts?.summaries ?? 0} summaries.
      </p>
      <p class="hint">
        Protected: {memoryHealth.protected_counts?.pinned ?? 0} pinned · {memoryHealth.protected_counts?.profile ?? 0} profile · {memoryHealth.protected_counts?.user_edited ?? 0} owner-edited.
      </p>
      <p class="hint">Oldest active: {healthTimestamp(memoryHealth.oldest_active_at_ms)} · Dirty awareness scopes: {memoryHealth.dirty_awareness_scopes ?? 0}.</p>
      <div class="memory-health-maintenance">
        <h4>Last maintenance run</h4>
        {#if memoryHealth.last_maintenance_run}
          <p class="hint">
            {memoryHealth.last_maintenance_run.kind} · finished {healthTimestamp(memoryHealth.last_maintenance_run.finished_at_ms)}
          </p>
          <p class="hint">Counts: {maintenanceRunCounts(memoryHealth.last_maintenance_run.counts)}</p>
          {#if memoryHealth.last_maintenance_run.error}
            <p class="alert alert--error" role="alert">{memoryHealth.last_maintenance_run.error}</p>
          {:else}
            <p class="hint">No error recorded.</p>
          {/if}
        {:else}
          <p class="hint">No maintenance run has completed yet.</p>
        {/if}
      </div>
    {:else}
      <p class="hint">Memory health is not available yet. Refresh to try again.</p>
    {/if}
  </div>

  <div class="settings-subsection" aria-labelledby="memory-maintenance-heading">
    <div class="settings-row" id="settings-row-memory-maintenance">
      <div class="settings-row-label">
        <h3 id="memory-maintenance-heading" tabindex="-1">Maintain memory</h3>
        <p>
          Consolidation finds memories that describe the same fact in different words and archives the
          extras. Rows are archived, not deleted: one row in each group stays active and the others remain
          in the library under Superseded.
        </p>
      </div>
      <Button
        variant="secondary"
        size="sm"
        disabled={app.memoryStatusLoading}
        onclick={() => void app.loadMemoryStatus()}
      >
        <RefreshCw class="icon-sm {app.memoryStatusLoading ? 'memory-spin' : ''}" aria-hidden="true" />
        {app.memoryStatusLoading ? 'Refreshing…' : 'Refresh maintenance'}
      </Button>
    </div>

    {#if app.memoryStatusError}
      <p class="alert alert--error" role="alert">{app.memoryStatusError}</p>
    {:else}
      <div class="memory-status-badges" role="list" aria-label="Maintenance job counts">
        {#each maintenanceStates as state (state)}
          <span
            class="badge"
            class:badge--warning={state === 'failed' && (maintenance?.failed ?? 0) > 0}
            class:badge--accent={state === 'running' && (maintenance?.running ?? 0) > 0}
            class:badge--success={state === 'done' && (maintenance?.done ?? 0) > 0}
            role="listitem"
          >
            {memoryJobStateLabels[state]} {maintenanceCount(state)}
          </span>
        {/each}
      </div>
      <p class="hint">
        {maintenanceState} Last completed {lastCompletedLabel(maintenance?.last_completed_at_ms)}.
      </p>
    {/if}

    <div class="memory-clear-controls">
      <label class="field">
        <span>Target</span>
        <select
          class="select"
          value={app.memoryConsolidateTarget}
          aria-label="Memory scope to consolidate"
          onchange={changeMaintenanceTarget}
        >
          {#each app.memoryMaintenanceTargets as target (target.value)}
            <option value={target.value}>{target.label}</option>
          {/each}
        </select>
      </label>
      <Button
        variant="secondary"
        disabled={app.memoryConsolidateBusy || !app.memoryEnabled}
        onclick={() => void app.consolidateMemory()}
      >
        {#if app.memoryConsolidateBusy}
          <RefreshCw class="icon-sm memory-spin" aria-hidden="true" /> Consolidating…
        {:else}
          <Database class="icon-sm" aria-hidden="true" /> Consolidate duplicates
        {/if}
      </Button>
    </div>
    {#if !app.memoryEnabled}
      <p class="hint" role="note">Consolidation needs memory resumed before it can run.</p>
    {:else}
      <p class="hint">
        Consolidating {maintenanceTargetLabel} archives duplicates; it never deletes a row. Rerunning on an
        already-consolidated scope changes nothing.
      </p>
    {/if}
  </div>

  <div class="settings-subsection" aria-labelledby="memory-summaries-heading">
    <div class="settings-row" id="settings-row-memory-summaries">
      <div class="settings-row-label">
        <h3 id="memory-summaries-heading" tabindex="-1">Continuity summaries</h3>
        <p>
          Summaries are derived and may be rebuilt. A replacement keeps the previous text for review, and
          an update that drops known names or identifiers is refused.
        </p>
      </div>
      <Button
        variant="secondary"
        size="sm"
        disabled={app.memorySummariesLoading}
        onclick={() => void app.loadMemorySummaries()}
      >
        <RefreshCw class="icon-sm {app.memorySummariesLoading ? 'memory-spin' : ''}" aria-hidden="true" />
        {app.memorySummariesLoading ? 'Refreshing…' : 'Refresh summaries'}
      </Button>
    </div>

    {#if app.memorySummariesError}
      <p class="alert alert--error" role="alert">{app.memorySummariesError}</p>
    {:else if app.memorySummariesLoading && !app.memorySummaries}
      <p class="hint" role="status">Loading summaries…</p>
    {:else if app.memorySummaries}
      {#if app.memorySummaries.project_summary}
        <article class="memory-project-item">
          <div class="memory-project-head">
            <h4 class="memory-project-title">Project summary</h4>
            {#if app.memorySummaries.project_summary.rejected_updates > 0}
              <span class="badge badge--warning">
                {rejectionLabel(app.memorySummaries.project_summary.rejected_updates)}
              </span>
            {/if}
          </div>
          <p>{app.memorySummaries.project_summary.summary}</p>
          {#if app.memorySummaries.project_summary.previous_summary}
            <details class="memory-source-excerpt">
              <summary>Previous summary</summary>
              <p>{app.memorySummaries.project_summary.previous_summary}</p>
              <p class="hint">
                Replaced {lastCompletedLabel(app.memorySummaries.project_summary.previous_updated_at_ms)}.
              </p>
            </details>
          {/if}
        </article>
      {/if}
      {#if app.memorySummaries.conversation_summaries.length}
        {#each app.memorySummaries.conversation_summaries as summary (`${summary.conversation_id ?? 'conversation'}-${summary.branch_id ?? summary.updated_at_ms}`)}
          <article class="memory-project-item">
            <div class="memory-project-head">
              <h4 class="memory-project-title">Conversation summary</h4>
              {#if summary.rejected_updates > 0}
                <span class="badge badge--warning">{rejectionLabel(summary.rejected_updates)}</span>
              {/if}
            </div>
            <p>{summary.summary}</p>
            {#if summary.previous_summary}
              <details class="memory-source-excerpt">
                <summary>Previous summary</summary>
                <p>{summary.previous_summary}</p>
                <p class="hint">Replaced {lastCompletedLabel(summary.previous_updated_at_ms)}.</p>
              </details>
            {/if}
          </article>
        {/each}
      {:else if !app.memorySummaries.project_summary}
        <p class="hint">
          No summary exists for this scope yet. Summaries appear after an eligible chat completes extraction.
        </p>
      {/if}
    {:else}
      <p class="hint">Summaries have not loaded yet. Use “Refresh summaries” to try again.</p>
    {/if}
  </div>

  <div class="settings-subsection" aria-labelledby="memory-projects-heading">
    <div class="settings-row" id="settings-row-memory-projects">
      <div class="settings-row-label">
        <h3 id="memory-projects-heading" tabindex="-1">Projects</h3>
        <p>
          Each project chooses how its chats use memory. Project memory never appears in another project or in
          global chats. {memoryModeChangeNote}
        </p>
      </div>
    </div>

    {#if !app.folders.length}
      <div class="empty-state memory-projects-empty">
        <FolderOpen class="icon" aria-hidden="true" />
        <h3>No projects yet</h3>
        <p>Create a project in the sidebar to choose project memory behavior, review its memories, or clear them.</p>
      </div>
    {:else}
      <div class="memory-project-list">
        {#each app.folders as folder (folder.id)}
          <article
            class="memory-project-item"
            id={`memory-project-${folder.id}`}
            tabindex="-1"
            aria-labelledby={`memory-project-name-${folder.id}`}
          >
            <div class="memory-project-head">
              <h4 id={`memory-project-name-${folder.id}`} class="memory-project-title">
                <ProjectIcon icon={folder.icon} color={folder.color} size={16} />
                <span>{folder.name}</span>
              </h4>
              <span class="badge">{memoryModeLabels[folder.memory_mode]}</span>
            </div>

            <label class="field">
              <span>Memory mode</span>
              <select
                class="select"
                aria-label={`Memory mode for ${folder.name}`}
                aria-describedby={`memory-project-help-${folder.id}`}
                value={folder.memory_mode}
                disabled={Boolean(app.folderMemoryModeBusy)}
                onchange={(event) => changeMode(folder, event)}
              >
                {#each memoryModeOptions as [value, label] (value)}
                  <option value={value}>{label}</option>
                {/each}
              </select>
            </label>
            <p class="hint" id={`memory-project-help-${folder.id}`}>
              {memoryModeExplanations[folder.memory_mode]}
            </p>

            {#if folder.memory_mode === 'inherit_global'}
              <p class="memory-inherited-note" role="note">
                <span class="badge badge--accent">Inherited global</span>
                Chats in this project also read eligible global memory after project memory. Global memory is never written from a project chat.
              </p>
            {/if}

            <div class="memory-project-actions">
              <span class="hint">{projectCountLabel(folder.id)}</span>
              <Button
                variant="danger"
                size="sm"
                disabled={app.memoryClearBusy}
                onclick={() => void app.clearMemories('project', folder.id)}
              >
                <Trash2 class="icon-sm" aria-hidden="true" /> Clear project memory
              </Button>
            </div>
          </article>
        {/each}
      </div>
      {#if app.memoryListCapped}
        <p class="hint" role="status">
          Project counts use the first {memoryListLimit} memories in the current list. Narrow the search or use
          scope filters to inspect a specific project.
        </p>
      {/if}
      {#if filtering}
        <p class="hint" role="status">
          Project counts reflect the current memory filters.
          <button class="link-button" type="button" onclick={() => app.resetMemoryFilters()}>Reset filters</button>
        </p>
      {/if}
      <p class="hint" role="note">
        Mode changes affect future runs only. Existing memories are kept and are never re-scoped or deleted.
      </p>
    {/if}
  </div>

  <div class="settings-row" id="settings-row-memory-library">
    <div class="settings-row-label">
      <h3>Memory library</h3>
      <p>
        {counts.total === 0
          ? 'No items in the current filter.'
          : `${counts.total} shown · ${counts.active} active${counts.superseded ? ` · ${counts.superseded} superseded` : ''} · ${counts.global} global · ${counts.project} project${counts.pinned ? ` · ${counts.pinned} pinned` : ''}`}
      </p>
    </div>
    <Button variant="primary" size="sm" disabled={!app.memoryEnabled} onclick={() => app.openMemoryEditor()}>
      <Plus class="icon-sm" aria-hidden="true" /> Add memory
    </Button>
  </div>

  <form class="memory-toolbar" role="search" aria-label="Search memories" onsubmit={searchNow}>
    <label class="field memory-search">
      <span>Search</span>
      <input
        class="input"
        type="search"
        bind:value={app.memoryQuery}
        oninput={scheduleSearch}
        placeholder="Search title, content, or keys…"
        maxlength="512"
      />
    </label>
    <label class="field">
      <span>Scope</span>
      <select class="select" value={app.memoryScopeFilter} onchange={(event) => { app.memoryScopeFilter = (event.currentTarget as HTMLSelectElement).value as 'all' | 'global' | 'project'; void app.loadMemories(); }}>
        <option value="all">All scopes</option>
        <option value="global">Global</option>
        <option value="project">Projects</option>
      </select>
    </label>
    <label class="field">
      <span>Status</span>
      <select class="select" value={app.memoryStatusFilter} onchange={(event) => { app.memoryStatusFilter = (event.currentTarget as HTMLSelectElement).value as 'active' | 'superseded' | 'all' | 'cold'; void app.loadMemories(); }}>
        <option value="active">Active</option>
        <option value="cold">Cold</option>
        <option value="superseded">Superseded</option>
        <option value="all">All statuses</option>
      </select>
    </label>
    <Button variant="secondary" type="submit" size="sm">
      <Search class="icon-sm" aria-hidden="true" /> Search
    </Button>
  </form>

  {#if filtering}
    <p class="hint">
      Filtered view.
      <button class="link-button" type="button" onclick={() => app.resetMemoryFilters()}>Reset filters</button>
    </p>
  {/if}

  {#if app.memoryLoading}
    <p class="hint memory-loading" role="status">Loading memories…</p>
  {:else if app.memoryError}
    <p class="alert alert--error" role="alert">{app.memoryError}</p>
    <div class="inline-actions">
      <Button variant="secondary" size="sm" onclick={() => void app.loadMemories()}>Try again</Button>
    </div>
  {:else if !app.memories.length}
    <div class="empty-state">
      <Brain class="icon" aria-hidden="true" />
      <h3>{filtering ? 'No memories match these filters' : 'No memories yet'}</h3>
      <p>
        {filtering
          ? 'Clear the search or filters to see other memories.'
          : app.memoryEnabled
            ? app.memoryAutoCapture
              ? 'Add a memory here, or let automatic capture learn from an eligible chat.'
              : 'Add a memory here, or turn automatic capture on so eligible chats can contribute.'
            : 'Resume memory before adding items.'}
      </p>
      {#if filtering}
        <Button variant="secondary" size="sm" onclick={() => app.resetMemoryFilters()}>Reset filters</Button>
      {:else}
        <Button variant="primary" size="sm" disabled={!app.memoryEnabled} onclick={() => app.openMemoryEditor()}>
          <Plus class="icon-sm" aria-hidden="true" /> Add memory
        </Button>
      {/if}
    </div>
  {:else}
    <div class="memory-list">
      {#each app.memories as item (item.id)}
        <article class="memory-item" aria-labelledby={`memory-title-${item.id}`}>
          <div class="memory-item-head">
            <h3 id={`memory-title-${item.id}`}>{item.title}</h3>
            <div class="memory-actions">
              <Button
                variant="ghost"
                size="sm"
                disabled={!app.memoryEnabled}
                title={app.memoryEnabled ? undefined : 'Memory is paused in Settings'}
                onclick={() => void app.toggleMemoryPinned(item)}
              >
                {#if item.pinned}
                  <PinOff class="icon-sm" aria-hidden="true" /> Unpin
                {:else}
                  <Pin class="icon-sm" aria-hidden="true" /> Pin
                {/if}
              </Button>
              <Button
                variant="ghost"
                size="sm"
                disabled={!app.memoryEnabled}
                title={app.memoryEnabled ? undefined : 'Memory is paused in Settings'}
                onclick={() => app.openMemoryEditor(item)}
              >
                <Pencil class="icon-sm" aria-hidden="true" /> Edit
              </Button>
              <Button variant="ghost" size="sm" onclick={() => void app.deleteMemory(item.id, item.title)}>
                <Trash2 class="icon-sm" aria-hidden="true" /> Delete
              </Button>
              {#if item.status === 'active' && item.cold === true}
                <Button
                  variant="ghost"
                  size="sm"
                  label={app.memoryLifecycleBusy[item.id]
                    ? `Warming…: ${item.title}`
                    : `Warm memory ${item.title}`}
                  disabled={app.memoryLifecycleBusy[item.id] === true}
                  onclick={() => warmMemory(item.id)}
                >
                  {app.memoryLifecycleBusy[item.id] ? 'Warming…' : 'Warm'}
                </Button>
              {:else if item.status === 'active'}
                <Button
                  variant="ghost"
                  size="sm"
                  label={app.memoryLifecycleBusy[item.id]
                    ? `Moving…: ${item.title}`
                    : `Move to cold: ${item.title}`}
                  disabled={app.memoryLifecycleBusy[item.id] === true}
                  onclick={() => moveToCold(item.id)}
                >
                  {app.memoryLifecycleBusy[item.id] ? 'Moving…' : 'Move to cold'}
                </Button>
              {:else if item.status === 'superseded'}
                <Button
                  variant="ghost"
                  size="sm"
                  label={app.memoryLifecycleBusy[item.id]
                    ? `Restoring…: ${item.title}`
                    : `Restore memory ${item.title}`}
                  disabled={app.memoryLifecycleBusy[item.id] === true}
                  onclick={() => restoreMemory(item.id)}
                >
                  {app.memoryLifecycleBusy[item.id] ? 'Restoring…' : 'Restore'}
                </Button>
              {/if}
            </div>
          </div>

          <div class="memory-badges">
            <span class="badge badge--accent">{memoryKindLabels[item.kind]}</span>
            <span class="badge">{scopeName(item)}</span>
            <span class="badge">{memoryOriginLabels[item.origin]}</span>
            {#if item.user_edited}<span class="badge badge--accent">Owner-edited</span>{/if}
            {#if memoryEvidenceBadge(item)}
              {@const evidence = memoryEvidenceBadge(item)}
              <span class="badge" class:badge--accent={evidence?.tone === 'accent'} class:badge--warning={evidence?.tone === 'warning'}>
                {evidence?.label}
              </span>
            {/if}
            {#if item.pinned}<span class="badge badge--accent">Pinned</span>{/if}
            {#if item.cold === true}<span class="badge badge--warning">Cold</span>{/if}
            {#if item.sensitivity === 'sensitive'}<span class="badge badge--danger">Sensitive</span>{/if}
            {#if item.status === 'superseded'}
              <span class:badge--accent={item.superseded_reason === 'duplicate'} class:badge--warning={item.superseded_reason === 'contradicted'} class="badge">
                {memorySupersededLabel(item)}
              </span>
            {/if}
          </div>

          {#if app.memoryLifecycleError[item.id]}
            <p class="alert alert--error" role="alert">{app.memoryLifecycleError[item.id]}</p>
          {/if}
          <p class="memory-item-content">{item.content}</p>

          <div class="memory-meta">
            <span>Confidence {Math.round(item.confidence * 100)}%</span>
            <span>Importance {item.importance}/5</span>
            <span>{item.use_count === 1 ? 'Used once' : `Used ${item.use_count} times`}</span>
            <span>{item.last_used_at_ms ? `Last used ${formatAbsoluteTimestamp(item.last_used_at_ms)}` : 'Never used'}</span>
            <span>Updated {formatAbsoluteTimestamp(item.updated_at_ms)}</span>
            {#if item.status === 'superseded'}
              <span>Valid until {item.valid_to_ms ? dateLabel(item.valid_to_ms) : 'unknown'}</span>
              <span>{memorySupersededLabel(item)}</span>
            {:else}
              <span>Valid since {dateLabel(item.valid_from_ms)}</span>
            {/if}
          </div>

          {#if item.user_edited}
            <p class="hint memory-protected-note" role="note">
              Owner-edited; protected from automatic supersession.
            </p>
          {/if}

          {#if item.source_label || item.source_conversation_id}
            <p class="memory-source">
              {#if item.source_conversation_id}
                From “{item.source_label ?? 'a chat'}”.
              {:else}
                Source chat deleted; retained label “{item.source_label ?? 'unavailable'}”.
              {/if}
            </p>
          {:else}
            <p class="memory-source">No chat source.</p>
          {/if}

          {#if item.source_excerpt}
            <details class="memory-source-excerpt">
              <summary>Source excerpt</summary>
              <blockquote>{item.source_excerpt}</blockquote>
              <p class="hint memory-evidence-note" role="note">
                {hasVerbatimEvidence(item) ? verbatimEvidenceNote : unverifiedEvidenceNote}
              </p>
            </details>
          {/if}

          {#if item.retrieval_keys}
            <p class="hint">Retrieval keys: {item.retrieval_keys}</p>
          {/if}
          {#if item.entities.length}
            <p class="hint">Entities: {item.entities.join(', ')}</p>
          {/if}
        </article>
      {/each}
    </div>

    {#if app.memoryListCapped}
      <p class="hint memory-limit" role="status">
        Showing the first {memoryListLimit} memories. Narrow the search or scope filters to find more.
      </p>
    {/if}
  {/if}

  <div class="settings-row" id="settings-row-memory-clear">
    <div class="settings-row-label">
      <h3>Clear memories</h3>
      <p>
        Permanently delete {clearTargetLabel()}. Clearing does not delete conversations.
        {#if !app.folders.length}Project memory is unavailable until a project exists.{/if}
      </p>
    </div>
    <div class="memory-clear-controls">
      <label class="field">
        <span>Target</span>
        <select class="select" bind:value={app.memoryClearTarget} aria-label="Memories to clear">
          {#each app.memoryClearTargets as target (target.value)}
            <option value={target.value}>{target.label}</option>
          {/each}
        </select>
      </label>
      <Button variant="danger" disabled={app.memoryClearBusy} onclick={() => void app.clearMemoryTarget()}>
        {app.memoryClearBusy ? 'Clearing…' : 'Clear memories'}
      </Button>
    </div>
  </div>

  <div class="settings-row" id="settings-row-memory-index">
    <div class="settings-row-label">
      <h3>Memory index</h3>
      <p>Rebuild the local memory search index if memory retrieval looks stale. Canonical memories are not changed.</p>
    </div>
    <Button variant="secondary" disabled={app.memoryRebuilding} onclick={() => void app.rebuildMemoryIndex()}>
      {#if app.memoryRebuilding}
        <RefreshCw class="icon-sm memory-spin" aria-hidden="true" /> Rebuilding…
      {:else}
        <Database class="icon-sm" aria-hidden="true" /> Rebuild memory index
      {/if}
    </Button>
  </div>

  <p class="hint">
    Memory sensitivity is shown as a badge. Values are stored as plain text; do not store passwords, API keys, or private keys.
  </p>
</section>
