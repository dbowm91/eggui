<script lang="ts">
  import { Download, FileText } from '@lucide/svelte';
  import type { ResearchPaper } from '../../api';
  import { formatBytes } from '../../format';

  let { paper }: { paper: ResearchPaper } = $props();
  const citationLabel = $derived(
    paper.cited_sources === 1
      ? '1 cited source'
      : `${paper.cited_sources} cited sources`
  );
</script>

<a
  class="research-paper-card"
  href="/api/v1/attachments/{encodeURIComponent(paper.attachment_id)}"
  download={paper.name}
>
  <span class="research-paper-icon" aria-hidden="true"><FileText class="icon" /></span>
  <span class="research-paper-copy">
    <span class="research-paper-title">{paper.title}</span>
    <span class="research-paper-meta">
      PDF · {citationLabel} · {formatBytes(paper.bytes)}
      {#if paper.verification === 'verified'} · evidence checked{:else} · draft verification{/if}
    </span>
  </span>
  <span class="research-paper-download">
    <Download class="icon-sm" aria-hidden="true" />
    <span>Download</span>
  </span>
</a>
