<script lang="ts">
  import { Code2, ExternalLink, TriangleAlert } from '@lucide/svelte';
  import type { CodingResultPart } from '../../api';
  import { app } from '../../app-state.svelte';
  import { formatDuration } from '../../format';
  import Button from '../ui/Button.svelte';

  let { result }: { result: CodingResultPart } = $props();

  const elapsed = $derived(
    result.elapsed_seconds === null ? '' : `Finished in ${formatDuration(result.elapsed_seconds * 1_000)}`
  );

  function openWorkspace(trigger: HTMLElement) {
    app.openCodingWorkspace(result.workspace_id, trigger);
  }
</script>

<section class="coding-result" aria-label="Coding result" data-workspace-id={result.workspace_id}>
  <header class="coding-result-head">
    <div class="coding-result-title">
      <span class="coding-result-kicker"><Code2 class="icon-sm" aria-hidden="true" /> Coding</span>
      {#if result.workspace_title}
        <h3>{result.workspace_title}</h3>
      {/if}
    </div>
    {#if elapsed}
      <span class="coding-result-meta">{elapsed}</span>
    {/if}
  </header>

  {#if result.summary}
    <p class="coding-result-summary" dir="auto">{result.summary}{#if result.summary_truncated}<span class="coding-result-ellipsis" aria-label="Summary truncated">…</span>{/if}</p>
  {:else}
    <p class="coding-result-summary coding-result-empty">The coding turn finished without a summary.</p>
  {/if}
  {#if result.summary_truncated}
    <p class="coding-result-note">The summary is truncated for display.</p>
  {/if}

  <div class="coding-result-columns">
    <section class="coding-result-section" aria-label="Changed files">
      <h4>Changed files</h4>
      {#if result.changed_files.length}
        <ul class="coding-result-files">
          {#each result.changed_files as file (file)}
            <li><code>{file}</code></li>
          {/each}
        </ul>
        {#if result.changed_files_truncated}
          <p class="coding-result-note">
            {#if result.changed_files_total && result.changed_files_total > result.changed_files.length}
              Showing the first {result.changed_files.length} of {result.changed_files_total} changed files.
            {:else}
              Showing the first {result.changed_files.length} changed files; more were omitted.
            {/if}
          </p>
        {/if}
      {:else}
        <p class="coding-result-note">No changed files were reported.</p>
      {/if}
    </section>

    {#if result.artifacts.length}
      <section class="coding-result-section" aria-label="Artifacts">
        <h4>Artifacts</h4>
        <ul class="coding-result-files">
          {#each result.artifacts as artifact (artifact)}
            <li><code>{artifact}</code></li>
          {/each}
        </ul>
        {#if result.artifacts_truncated}
          <p class="coding-result-note">More artifact names are omitted.</p>
        {/if}
      </section>
    {/if}
  </div>

  {#if result.warnings.length}
    <section class="coding-result-warnings" aria-label="Coding warnings">
      <h4><TriangleAlert class="icon-sm" aria-hidden="true" /> Warnings</h4>
      <ul>
        {#each result.warnings as warning (warning)}
          <li>{warning}</li>
        {/each}
      </ul>
      {#if result.warnings_truncated}
        <p class="coding-result-note">More warnings are omitted.</p>
      {/if}
    </section>
  {/if}

  <footer class="coding-result-actions">
    <Button
      variant="secondary"
      size="sm"
      onclick={(event) => openWorkspace(event.currentTarget as HTMLElement)}
    >
      <ExternalLink class="icon-sm" aria-hidden="true" /> Open workspace
    </Button>
  </footer>
</section>

<style>
  .coding-result {
    display: grid;
    gap: 10px;
    margin-top: 10px;
    border: 1px solid var(--border);
    border-radius: 12px;
    background: color-mix(in srgb, var(--surface) 78%, transparent);
    padding: 12px;
  }

  .coding-result-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }

  .coding-result-title {
    display: grid;
    gap: 3px;
    min-width: 0;
  }

  .coding-result-kicker {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--accent-text);
    font-size: var(--fs-md);
    font-weight: 650;
    letter-spacing: 0.02em;
    text-transform: uppercase;
  }

  .coding-result-title h3 {
    margin: 0;
    font-size: var(--fs-lg);
    overflow-wrap: anywhere;
  }

  .coding-result-meta {
    color: var(--faint);
    font: var(--fs-md)/1.5 var(--font-mono);
    white-space: nowrap;
  }

  .coding-result-summary {
    margin: 0;
    color: var(--text);
    font-size: var(--fs-base);
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .coding-result-empty {
    color: var(--muted);
  }

  .coding-result-ellipsis {
    color: var(--muted);
  }

  .coding-result-columns {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
    gap: 12px;
  }

  .coding-result-section h4,
  .coding-result-warnings h4 {
    display: flex;
    align-items: center;
    gap: 5px;
    margin: 0 0 4px;
    color: var(--muted);
    font-size: var(--fs-md);
    font-weight: 650;
    letter-spacing: 0.02em;
    text-transform: uppercase;
  }

  .coding-result-files {
    display: grid;
    gap: 2px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .coding-result-files code {
    font-size: var(--fs-md);
    overflow-wrap: anywhere;
  }

  .coding-result-note {
    margin: 4px 0 0;
    color: var(--faint);
    font-size: var(--fs-md);
    line-height: 1.45;
  }

  .coding-result-warnings {
    border-top: 1px dashed var(--border);
    padding-top: 8px;
  }

  .coding-result-warnings h4 {
    color: var(--warning-text, var(--muted));
  }

  .coding-result-warnings ul {
    display: grid;
    gap: 3px;
    margin: 0;
    padding-left: 17px;
    color: var(--muted);
    font-size: var(--fs-md);
    line-height: 1.45;
  }

  .coding-result-actions {
    display: flex;
    justify-content: flex-end;
  }
</style>
