<script lang="ts">
  import { Download, FileText, LibraryBig } from '@lucide/svelte';
  import {
    saveLibraryAsset,
    type ResearchPaper,
    type ResearchPaperExport
  } from '../../api';
  import { formatBytes } from '../../format';
  import { toasts } from '../../toasts.svelte';

  let { paper }: { paper: ResearchPaper } = $props();
  let saving = $state(false);
  let saved = $state(false);

  async function saveToLibrary() {
    if (saving) return;
    saving = true;
    try {
      const result = await saveLibraryAsset(paper.attachment_id);
      saved = true;
      if (result.created) toasts.success('Saved to Library.');
      else toasts.info('Already in Library.');
    } catch (cause) {
      toasts.error(cause instanceof Error ? cause.message : 'The report could not be saved.');
    } finally {
      saving = false;
    }
  }

  function formatLabel(format: string) {
    const normalized = format.toLowerCase();
    if (normalized === 'pdf') return 'PDF';
    if (normalized === 'markdown' || normalized === 'md') return 'Markdown';
    const label = normalized.replace(/[^a-z0-9]+/g, ' ').trim();
    return label ? label.slice(0, 16).toUpperCase() : 'File';
  }

  const actions = $derived.by<ResearchPaperExport[]>(() => {
    if (paper.exports?.length) return paper.exports;
    // Old messages carry only the primary PDF fields.
    return [{
      format: 'pdf',
      attachment_id: paper.attachment_id,
      name: paper.name,
      bytes: paper.bytes
    }];
  });
  const formatSummary = $derived(
    [...new Set(actions.map(action => formatLabel(action.format)))].join(' + ')
  );
  const citationLabel = $derived(
    paper.cited_sources === 1
      ? '1 cited source'
      : `${paper.cited_sources} cited sources`
  );
  const auditLabel = $derived.by(() => {
    const audit = paper.audit;
    if (paper.verification === 'verified') {
      return audit?.passed ? 'citation audit passed' : audit ? 'evidence checked' : 'evidence checked';
    }
    if (audit && !audit.passed) {
      const count = Math.max(
        audit.unknown_citations + audit.uncited_paragraphs + audit.numeric_mismatches,
        audit.issues?.length ?? 0
      );
      return `draft · ${count} ${count === 1 ? 'issue' : 'issues'}`;
    }
    return 'draft verification';
  });
</script>

<div class="research-paper-wrap">
<section class="research-paper-card" aria-label="Research report">
  <span class="research-paper-icon" aria-hidden="true"><FileText class="icon" /></span>
  <span class="research-paper-copy">
    <span class="research-paper-title">{paper.title}</span>
    <span class="research-paper-meta">
      {formatSummary} · {citationLabel} · {formatBytes(paper.bytes)} · {auditLabel}
    </span>
  </span>
  <span class="research-paper-actions">
    {#each actions as action}
      {@const label = formatLabel(action.format)}
      <a
        class="research-paper-download"
        data-format={action.format}
        href="/api/v1/attachments/{encodeURIComponent(action.attachment_id)}"
        download={action.name}
        aria-label="Download {paper.title} as {label}"
      >
        <Download class="icon-sm" aria-hidden="true" />
        <span>{label}</span>
      </a>
    {/each}
  </span>
</section>
<button
  class="btn btn--ghost btn--sm research-paper-save"
  type="button"
  disabled={saving}
  onclick={() => void saveToLibrary()}
>
  <LibraryBig class="icon-sm" aria-hidden="true" />
  {saving ? 'Saving…' : saved ? 'Saved to Library' : 'Save to Library'}
</button>
</div>
