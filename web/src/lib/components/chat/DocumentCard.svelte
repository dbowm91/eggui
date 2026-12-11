<script lang="ts">
  import {
    Download,
    FileSpreadsheet,
    FileText,
    LibraryBig,
    Presentation,
    TriangleAlert
  } from '@lucide/svelte';
  import type { DocumentPart } from '../../api';
  import {
    documentDownloadUrl,
    documentFormatLabel,
    documentLibraryHref,
    documentSizeLabel
  } from '../../documents';

  let { part }: { part: DocumentPart } = $props();

  const downloadUrl = $derived(documentDownloadUrl(part.attachment_id));
  const libraryHref = $derived(
    part.library_asset_id ? documentLibraryHref(part.library_asset_id) : ''
  );
</script>

<section class="document-card" aria-label="Generated document" data-format={part.format}>
  <span class="document-icon" aria-hidden="true">
    {#if part.format === 'xlsx'}
      <FileSpreadsheet class="icon" />
    {:else if part.format === 'pptx'}
      <Presentation class="icon" />
    {:else}
      <FileText class="icon" />
    {/if}
  </span>
  <span class="document-copy">
    <span class="document-kicker">
      {documentFormatLabel(part.format)} · {documentSizeLabel(part.bytes)}
    </span>
    <h3 class="document-title" dir="auto">{part.title}</h3>
    <span class="document-name" dir="auto">{part.name}</span>
  </span>
  <span class="document-actions">
    {#if libraryHref}
      <a class="btn btn--ghost btn--sm document-library" href={libraryHref}>
        <LibraryBig class="icon-sm" aria-hidden="true" />
        <span>Library</span>
      </a>
    {/if}
    <a
      class="btn btn--secondary btn--sm document-download"
      href={downloadUrl}
      download={part.name}
      aria-label="Download {part.title}"
    >
      <Download class="icon-sm" aria-hidden="true" />
      <span>Download</span>
    </a>
  </span>
  {#if part.warnings.length}
    <ul class="document-warnings" aria-label="Document warnings" dir="auto">
      {#each part.warnings as warning, index (index)}
        <li>
          <TriangleAlert class="icon-sm" aria-hidden="true" />
          <span>{warning}</span>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .document-card {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    gap: 10px 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: color-mix(in srgb, var(--surface) 82%, transparent);
    padding: 12px 14px;
    overflow-wrap: anywhere;
  }

  .document-icon {
    display: grid;
    place-items: center;
    flex: 0 0 auto;
    width: 36px;
    height: 36px;
    border-radius: var(--radius-sm);
    background: color-mix(in srgb, var(--accent) 12%, transparent);
    color: var(--accent);
  }

  .document-copy {
    display: grid;
    flex: 1 1 220px;
    gap: 2px;
    min-width: 0;
  }

  .document-kicker {
    color: var(--text-muted);
    font-size: var(--fs-md);
    letter-spacing: 0.02em;
    text-transform: uppercase;
  }

  .document-title {
    margin: 0;
    font-size: inherit;
    font-weight: 600;
  }

  .document-name {
    color: var(--text-muted);
    font-size: var(--fs-md);
  }

  .document-actions {
    display: flex;
    flex: 0 0 auto;
    flex-wrap: wrap;
    gap: 6px;
  }

  .document-warnings {
    display: grid;
    flex: 1 1 100%;
    gap: 4px;
    margin: 2px 0 0;
    padding: 0;
    list-style: none;
    color: var(--text-muted);
    font-size: var(--fs-md);
  }

  .document-warnings li {
    display: flex;
    gap: 6px;
    align-items: flex-start;
  }

  .document-warnings :global(svg) {
    flex: 0 0 auto;
    margin-top: 1px;
    color: var(--warning, #b45309);
  }
</style>
