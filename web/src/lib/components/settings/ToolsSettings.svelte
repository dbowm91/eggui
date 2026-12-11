<script lang="ts">
  import { onMount } from 'svelte';
  import { RotateCcw, Search } from '@lucide/svelte';
  import Button from '../ui/Button.svelte';
  import type { ToolCategoryName, ToolRow } from '../../api';
  import { ToolsState, toolsState } from '../../tools-state.svelte';
  import { formatBytes } from '../../format';
  import {
    capabilityLabel,
    coreCount,
    filterTools,
    groupByWire,
    groupTools,
    managedByLabel,
    managedByLink,
    surfaceLabel,
    tierLabel,
    toolNote,
    toolRowState
  } from '../../tools-settings';

  let { store = toolsState }: { store?: ToolsState } = $props();

  let query = $state('');

  // Chat M014: the filter-first presentation. The catalog opens closed and
  // the category list is the way in — a chosen group shows its rows, and a
  // typed query shows every group the query matched.
  let selectedGroup = $state<ToolCategoryName | null>(null);

  const groups = $derived(groupTools(filterTools(store.tools, query)));
  // Tools M005: the page reports the measured cost of a new chat's tool
  // definitions against the goal, so an owner can see a surface growing before
  // a run has to report it.
  const overBudget = $derived(
    !!store.surface && store.surface.definition_bytes > store.surface.soft_bytes
  );
  const searching = $derived(query.trim().length > 0);
  // Tools M007: how many rows a new chat is given before it has to ask.
  const core = $derived(coreCount(store.tools));
  // A chosen group that the current filter has emptied falls back to the
  // filter's own result, so the panel never shows a stale selection.
  const openGroup = $derived(
    selectedGroup && groups.some(group => group.category === selectedGroup) ? selectedGroup : null
  );
  // The groups whose rows are shown. Every other group keeps its rows in the
  // DOM, hidden: a deferred control is deferred, not removed.
  const shownGroups = $derived(
    openGroup
      ? groups.filter(group => group.category === openGroup)
      : searching
        ? groups
        : []
  );

  onMount(() => {
    void store.load();
    // Two tabs are last-write-wins; refetch when this one comes back so the
    // page never shows a stale effective set.
    const refresh = () => void store.load();
    window.addEventListener('focus', refresh);
    return () => window.removeEventListener('focus', refresh);
  });

  function toggle(tool: ToolRow, event: Event) {
    void store.toggle(tool, (event.currentTarget as HTMLInputElement).checked);
  }

  /** One interaction opens a group; the same control closes it again. */
  function selectGroup(category: ToolCategoryName) {
    selectedGroup = selectedGroup === category ? null : category;
  }

  function isShown(category: ToolCategoryName): boolean {
    return shownGroups.some(group => group.category === category);
  }
</script>

<div class="tools-settings">
  <div class="tools-head">
    <label class="field tools-search">
      <span class="tools-search-label"><Search class="icon-sm" aria-hidden="true" /> Search tools</span>
      <input
        class="input"
        type="search"
        placeholder="Filter by name, id or category"
        autocomplete="off"
        bind:value={query}
      />
    </label>
    <div class="tools-summary" aria-live="polite">
      <strong>{store.effective} of {store.tools.length} active for a new chat</strong>
      <p>
        Changes apply to the next run. A run authorizes its tool set once at start and loads the
        rest on request, so an answer already in progress keeps the set it began with.
      </p>
      {#if store.surface}
        <p class="hint tools-surface" class:is-over={overBudget}>
          A new chat starts with {core} core {core === 1 ? 'tool' : 'tools'}; every other tool it is
          allowed is loaded on request through <code>tool_search</code>. Tool definitions: {formatBytes(
            store.surface.definition_bytes
          )} of a {formatBytes(store.surface.soft_bytes)} goal. {overBudget
            ? 'Over the goal, the run still starts and records a note.'
            : 'A surface over the goal still runs.'}
        </p>
      {/if}
      {#if store.overrides > 0}
        <p class="hint">{store.overrides} {store.overrides === 1 ? 'tool is' : 'tools are'} changed from the defaults.</p>
      {/if}
    </div>
    <Button
      variant="ghost"
      size="sm"
      onclick={() => void store.reset()}
      disabled={store.busy !== '' || store.overrides === 0}
      title="Delete every per-tool setting; the coarse switches are untouched"
    >
      <RotateCcw class="icon-sm" aria-hidden="true" /> Reset to defaults
    </Button>
  </div>

  {#if store.error}
    <p class="alert alert--error" role="alert">{store.error}</p>
  {/if}

  {#if store.loading && !store.loaded}
    <p class="hint">Loading tools…</p>
  {/if}

  {#if groups.length > 0}
    <section class="tools-groups" aria-labelledby="tools-groups-title">
      <h3 class="tools-groups-title" id="tools-groups-title">Tool categories</h3>
      <p class="hint tools-groups-hint">
        The catalog is closed by default. Choose a category to see its tools, or search by name,
        id or category.
      </p>
      <ul class="tools-groups-list">
        {#each groups as group (group.category)}
          <li>
            <button
              type="button"
              class="btn btn--secondary tools-group-button"
              data-group={group.category}
              aria-expanded={openGroup === group.category}
              aria-controls={`tools-group-${group.category}`}
              onclick={() => selectGroup(group.category)}
            >
              <span class="tools-group-name">{group.label + ' '}</span>
              <span class="tools-group-count">({group.tools.length} {group.tools.length === 1 ? 'tool' : 'tools'})</span>
            </button>
          </li>
        {/each}
      </ul>
    </section>
  {/if}

  {#each groups as group (group.category)}
    <!-- "Browser tools", not "Browser": the browser and plugins settings blocks
         are regions of their own, and two landmarks may not share a name. -->
    <section
      class="tools-group"
      id={`tools-group-${group.category}`}
      aria-label={`${group.label} tools`}
      hidden={!isShown(group.category)}
    >
      <h3>{group.label}</h3>
      <ul class="tools-list">
        {#each groupByWire(group.tools) as wire (wire.wire)}
          {#if wire.tools.length > 1}
            <li class="tools-wire">
              <code>{wire.wire}</code>
              <span>one tool · {wire.tools.length} actions, each switchable on its own</span>
            </li>
          {/if}
        {#each wire.tools as tool (tool.id)}
          {@const rowState = toolRowState(tool)}
          <li class="tools-row" class:is-off={rowState === 'off'} class:is-pending={rowState === 'pending'}>
            <div class="tools-row-text">
              <p class="tools-row-title">
                <span class="tools-name">{tool.name}</span>
                <code>{tool.id}</code>
              </p>
              <p>{tool.description}</p>
              <p class="tools-badges">
                <span class="badge" class:badge--success={tool.tier === 'core'} data-tier={tool.tier}>
                  {tierLabel(tool.tier)}
                </span>
                {#if tool.action}
                  <span class="badge badge--accent">action: {tool.action}</span>
                {/if}
                <span class="badge">{capabilityLabel(tool.capability)}</span>
                {#each tool.surfaces as surface (surface)}
                  <span class="badge badge--accent">{surfaceLabel(surface)}</span>
                {/each}
              </p>
              {#if toolNote(tool)}
                <p class="hint tools-note">{toolNote(tool)}</p>
              {/if}
            </div>
            {#if rowState === 'managed'}
              <a class="tools-managed" href={managedByLink(tool.managed_by ?? '')}>
                Managed by {managedByLabel(tool.managed_by ?? '')}
              </a>
            {:else}
              <label class="check-row tools-toggle">
                <input
                  type="checkbox"
                  aria-label={`Enable ${tool.name}`}
                  checked={tool.enabled}
                  disabled={!tool.available || store.busy === tool.id}
                  onchange={(event) => toggle(tool, event)}
                />
                <span>{tool.enabled ? 'On' : 'Off'}</span>
              </label>
            {/if}
          </li>
        {/each}
        {/each}
      </ul>
    </section>
  {/each}

  {#if store.loaded && groups.length === 0}
    <p class="hint">
      {#if searching}
        No tool matches “{query}”.
      {:else}
        No tools are available.
      {/if}
    </p>
  {/if}
</div>

<style>
  .tools-head {
    display: flex;
    align-items: flex-start;
    gap: 16px;
    flex-wrap: wrap;
    margin-bottom: 18px;
  }

  .tools-search {
    flex: 1;
    min-width: 220px;
    max-width: 340px;
  }

  .tools-search-label {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .tools-summary {
    flex: 2;
    min-width: 240px;
  }

  .tools-summary strong {
    display: block;
    font-size: var(--fs-lg);
  }

  .tools-summary p {
    margin: 3px 0 0;
    color: var(--muted);
    font-size: var(--fs-base);
    line-height: 1.5;
  }

  .tools-groups {
    margin: 0 0 4px;
    padding: 12px 14px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--surface-raised);
  }

  .tools-groups-title {
    margin: 0 0 2px;
    font-size: var(--fs-base);
    letter-spacing: 0.02em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .tools-groups-hint {
    margin: 0 0 10px;
    color: var(--muted);
    font-size: var(--fs-base);
    line-height: 1.5;
  }

  .tools-groups-list {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(180px, 1fr));
    gap: 6px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .tools-group-button {
    width: 100%;
    min-height: 34px;
    padding: 0 12px;
    justify-content: space-between;
    font-weight: 600;
  }

  .tools-group-button[aria-expanded='true'] {
    border-color: color-mix(in srgb, var(--accent) 36%, var(--border));
    background: var(--accent-weak);
    color: var(--accent-text);
  }

  .tools-group-count {
    color: var(--muted);
    font-size: var(--fs-md);
    font-weight: 500;
  }

  .tools-group-button[aria-expanded='true'] .tools-group-count {
    color: inherit;
  }

  .tools-group {
    margin-top: 18px;
  }

  .tools-group[hidden] {
    display: none;
  }

  .tools-wire {
    display: flex;
    align-items: baseline;
    gap: 8px;
    flex-wrap: wrap;
    padding-top: 4px;
    color: var(--muted);
    font-size: var(--fs-md);
  }

  .tools-wire code {
    color: var(--text);
    font-size: var(--fs-base);
    font-weight: 600;
  }

  .tools-surface.is-over {
    color: var(--warning);
  }

  .tools-group h3 {
    margin: 0 0 8px;
    font-size: var(--fs-base);
    letter-spacing: 0.02em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .tools-list {
    display: grid;
    gap: 8px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .tools-row {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 16px;
    padding: 12px 14px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--surface-raised);
  }

  .tools-row.is-off {
    opacity: 0.72;
  }

  .tools-row.is-pending {
    border-style: dashed;
  }

  .tools-row-text {
    min-width: 0;
    flex: 1;
  }

  .tools-row-text p {
    margin: 0;
    color: var(--muted);
    font-size: var(--fs-base);
    line-height: 1.5;
  }

  .tools-row-title {
    display: flex;
    align-items: baseline;
    gap: 8px;
    flex-wrap: wrap;
  }

  .tools-name {
    color: var(--text);
    font-size: var(--fs-lg);
    font-weight: 600;
  }

  .tools-row-title code {
    color: var(--muted);
    font-size: var(--fs-md);
  }

  .tools-badges {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
    margin-top: 8px !important;
  }

  .tools-note {
    margin-top: 6px !important;
  }

  .tools-toggle {
    flex-shrink: 0;
  }

  .tools-managed {
    flex-shrink: 0;
    color: var(--accent-text);
    font-size: var(--fs-base);
    font-weight: 600;
    text-underline-offset: 2px;
  }
</style>
