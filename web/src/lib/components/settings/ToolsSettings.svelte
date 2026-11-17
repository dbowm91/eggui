<script lang="ts">
  import { onMount } from 'svelte';
  import { RotateCcw, Search } from '@lucide/svelte';
  import Button from '../ui/Button.svelte';
  import type { ToolRow } from '../../api';
  import { ToolsState, toolsState } from '../../tools-state.svelte';
  import McpServersSection from './McpServersSection.svelte';
  import {
    capabilityLabel,
    filterTools,
    groupTools,
    managedByLabel,
    managedByLink,
    surfaceLabel,
    toolNote,
    toolRowState
  } from '../../tools-settings';

  let { store = toolsState }: { store?: ToolsState } = $props();

  let query = $state('');

  const groups = $derived(groupTools(filterTools(store.tools, query)));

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
        Changes apply to the next run. A run resolves its tool set once at start, so an answer
        already in progress keeps the set it began with.
      </p>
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

  {#each groups as group (group.category)}
    <section class="tools-group" aria-labelledby={`tools-group-${group.category}`}>
      <h3 id={`tools-group-${group.category}`}>{group.label}</h3>
      <ul class="tools-list">
        {#each group.tools as tool (tool.id)}
          {@const rowState = toolRowState(tool)}
          <li class="tools-row" class:is-off={rowState === 'off'} class:is-pending={rowState === 'pending'}>
            <div class="tools-row-text">
              <p class="tools-row-title">
                <span class="tools-name">{tool.name}</span>
                <code>{tool.id}</code>
              </p>
              <p>{tool.description}</p>
              <p class="tools-badges">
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
      </ul>
    </section>
  {/each}

  {#if store.loaded && groups.length === 0}
    <p class="hint">No tool matches “{query}”.</p>
  {/if}

  <section class="tools-group tools-mcp" aria-labelledby="tools-mcp-title">
    <h3 id="tools-mcp-title">MCP servers</h3>
    {#if store.mcpAvailable}
      <!-- Integration M015: the section is self-contained. The catalog toggle
           above can only hide an approved server's tools; it can never expose
           an unapproved one. -->
      <McpServersSection />
    {:else}
      <p class="hint">
        MCP servers are not available in this build. The catalog toggle above can only hide an
        approved server's tools; it can never expose an unapproved one.
      </p>
    {/if}
  </section>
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
    font-size: 14px;
  }

  .tools-summary p {
    margin: 3px 0 0;
    color: var(--muted);
    font-size: 13px;
    line-height: 1.5;
  }

  .tools-group {
    margin-top: 18px;
  }

  .tools-group h3 {
    margin: 0 0 8px;
    font-size: 13px;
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
    font-size: 13px;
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
    font-size: 14px;
    font-weight: 600;
  }

  .tools-row-title code {
    color: var(--muted);
    font-size: 12px;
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
    font-size: 13px;
    font-weight: 600;
    text-underline-offset: 2px;
  }

  .tools-mcp {
    padding-top: 12px;
    border-top: 1px solid var(--border);
  }
</style>
