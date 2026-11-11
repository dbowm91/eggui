<script lang="ts">
  import { BookOpenCheck, ChevronRight } from '@lucide/svelte';
  import type { ResearchBundlePart } from '../../api';
  import { formatDuration } from '../../format';

  let { bundle, parallel = false }: { bundle: ResearchBundlePart; parallel?: boolean } = $props();

  const sourceCount = $derived(bundle.source_count || bundle.sources.length);
  const tierLabel = $derived(bundle.tier === 'thorough' ? 'Thorough' : 'Standard');

  function coverageStatus(status: string): 'covered' | 'partial' | 'missing' | 'unknown' {
    return status === 'covered' || status === 'partial' || status === 'missing' ? status : 'unknown';
  }

  function safeHttpUrl(url: string): string | null {
    if (!url) return null;
    try {
      const parsed = new URL(url);
      return parsed.protocol === 'http:' || parsed.protocol === 'https:' ? parsed.href : null;
    } catch {
      return null;
    }
  }
</script>

<section class="research-bundle" aria-label="Research bundle: {bundle.question || 'evidence bundle'}">
  <header class="bundle-header">
    <span class="bundle-icon" aria-hidden="true"><BookOpenCheck class="icon-sm" /></span>
    <span class="bundle-title">Research bundle</span>
    <span class="badge badge--accent bundle-tier">{tierLabel}</span>
    {#if bundle.aspect}
      <span class="bundle-aspect" dir="auto">{bundle.aspect}</span>
    {/if}
    {#if parallel}
      <span class="badge bundle-parallel" title="One of several parallel evidence bundles">Parallel</span>
    {/if}
    <span class="bundle-meta">
      {formatDuration(bundle.elapsed_ms)} · {sourceCount} {sourceCount === 1 ? 'source' : 'sources'}
    </span>
  </header>

  {#if bundle.summary}
    <p class="bundle-summary" dir="auto">{bundle.summary}</p>
  {/if}

  {#if bundle.coverage.length}
    <ul class="bundle-coverage" aria-label="Coverage">
      {#each bundle.coverage as item, index (index)}
        {@const status = coverageStatus(item.status)}
        <li
          class="coverage-chip"
          class:coverage-chip--covered={status === 'covered'}
          class:coverage-chip--partial={status === 'partial'}
          class:coverage-chip--missing={status === 'missing'}
          class:coverage-chip--unknown={status === 'unknown'}
          title={item.note || undefined}
        >
          <span class="coverage-status">{item.status || 'unknown'}</span>
          {#if item.aspect}<span class="coverage-aspect" dir="auto">{item.aspect}</span>{/if}
        </li>
      {/each}
    </ul>
  {/if}

  {#if bundle.gaps.length}
    <section class="bundle-gaps" aria-label="Bundle gaps">
      <p class="bundle-section-label">Gaps</p>
      <ul class="bundle-gap-list" dir="auto">
        {#each bundle.gaps as gap, index (index)}
          <li>{gap}</li>
        {/each}
      </ul>
    </section>
  {/if}

  {#if bundle.claims.length}
    <section class="bundle-claims" aria-label="Claims">
      <p class="bundle-section-label">Claims</p>
      <ul class="claim-list" dir="auto">
        {#each bundle.claims as claim, index (index)}
          <li class="claim-item">
            <span class="claim-text">{claim.text}</span>
            {#if claim.source_ids.length}
              <span class="claim-sources" aria-label="Claim sources">
                {#each claim.source_ids as sourceId (sourceId)}
                  <span class="claim-source">[source:{sourceId}]</span>
                {/each}
              </span>
            {/if}
            {#if claim.conflicts?.length}
              <ul class="claim-conflicts" aria-label="Claim conflicts">
                {#each (claim.conflicts ?? []).slice(0, 3) as conflict, conflictIndex (conflictIndex)}
                  <li>
                    <span class="conflict-badge" aria-hidden="true">Conflict</span>
                    <span class="conflict-text">{conflict}</span>
                  </li>
                {/each}
              </ul>
            {/if}
          </li>
        {/each}
      </ul>
    </section>
  {/if}

  {#if bundle.sources.length}
    <details class="bundle-sources">
      <summary>
        <span>Sources ({bundle.sources.length})</span>
        <span class="bundle-chevron" aria-hidden="true"><ChevronRight class="icon-sm" /></span>
      </summary>
      <ol class="source-list">
        {#each bundle.sources as source, index (index)}
          {@const href = safeHttpUrl(source.url)}
          <li class="source-item">
            {#if href}
              <a class="source-title" href={href} target="_blank" rel="noopener noreferrer">
                {source.title || source.url}
              </a>
            {:else}
              <span class="source-title">{source.title || source.url || source.id || 'Untitled source'}</span>
            {/if}
            {#if source.url}<p class="source-url" dir="auto">{source.url}</p>{/if}
            <p class="source-meta">
              {#if source.id}<span class="source-id">[source:{source.id}]</span>{/if}
              {#if source.role}<span>{source.role}</span>{/if}
              {#if source.authority}<span>authority: {source.authority}</span>{/if}
              {#if source.confidence}<span>confidence: {source.confidence}</span>{/if}
              {#if source.relevance}<span>relevance: {source.relevance}</span>{/if}
            </p>
            {#if source.excerpt}<p class="source-excerpt" dir="auto">{source.excerpt}</p>{/if}
          </li>
        {/each}
      </ol>
    </details>
  {/if}
</section>

<style>
  .research-bundle {
    display: grid;
    gap: 10px;
    max-width: 720px;
    border: 1px solid color-mix(in srgb, var(--accent) 22%, var(--border));
    border-radius: var(--radius-md);
    background:
      linear-gradient(135deg, color-mix(in srgb, var(--accent) 6%, transparent), transparent 65%),
      var(--surface);
    color: var(--text);
    padding: 13px 14px;
  }

  .bundle-header {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 7px;
  }

  .bundle-icon {
    display: flex;
    flex: 0 0 auto;
    color: var(--accent);
  }

  .bundle-title {
    font-size: 13px;
    font-weight: 650;
  }

  .bundle-tier {
    min-height: 20px;
    padding: 1px 7px;
    font-size: 11px;
  }

  .bundle-aspect {
    color: var(--muted);
    font-size: 12px;
    overflow-wrap: anywhere;
  }

  .bundle-parallel {
    min-height: 20px;
    padding: 1px 7px;
    font-size: 11px;
  }

  .bundle-meta {
    margin-left: auto;
    color: var(--faint);
    font-size: 11.5px;
    white-space: nowrap;
  }

  .bundle-summary {
    margin: 0;
    color: var(--text);
    font-size: 13px;
    line-height: 1.55;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }

  .bundle-coverage {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .coverage-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    max-width: 100%;
    border: 1px solid var(--border);
    border-radius: var(--radius-full);
    background: var(--surface-raised);
    padding: 2px 8px;
    color: var(--muted);
    font-size: 11.5px;
    line-height: 1.4;
  }

  .coverage-status {
    font-weight: 650;
    text-transform: capitalize;
  }

  .coverage-aspect {
    max-width: 220px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .coverage-chip--covered {
    border-color: color-mix(in srgb, var(--success) 36%, var(--border));
    background: var(--success-weak);
    color: var(--success);
  }

  .coverage-chip--partial {
    border-color: color-mix(in srgb, var(--warning) 36%, var(--border));
    background: var(--warning-weak);
    color: var(--warning);
  }

  .coverage-chip--missing,
  .coverage-chip--unknown {
    color: var(--muted);
  }

  .bundle-section-label {
    margin: 0 0 4px;
    color: var(--muted);
    font-size: 11px;
    font-weight: 650;
    letter-spacing: 0.04em;
    text-transform: uppercase;
  }

  .bundle-gap-list {
    display: grid;
    gap: 3px;
    margin: 0;
    padding-left: 16px;
    color: var(--muted);
    font-size: 12.5px;
    line-height: 1.5;
  }

  .claim-list {
    display: grid;
    gap: 6px;
    margin: 0;
    padding-left: 16px;
    color: var(--text);
    font-size: 12.5px;
    line-height: 1.5;
  }

  .claim-item {
    overflow-wrap: anywhere;
  }

  .claim-sources {
    display: inline-flex;
    flex-wrap: wrap;
    gap: 4px;
    margin-left: 6px;
    vertical-align: baseline;
  }

  .claim-source {
    border: 1px solid var(--border);
    border-radius: var(--radius-full);
    background: var(--surface-raised);
    padding: 0 5px;
    color: var(--faint);
    font: 10.5px/1.6 var(--font-mono);
  }

  .claim-conflicts {
    display: grid;
    gap: 3px;
    margin: 4px 0 0;
    padding: 0;
    list-style: none;
  }

  .claim-conflicts li {
    display: flex;
    align-items: baseline;
    gap: 6px;
    color: var(--warning);
    font-size: 11.5px;
    line-height: 1.45;
  }

  .conflict-badge {
    flex: 0 0 auto;
    border: 1px solid color-mix(in srgb, var(--warning) 40%, var(--border));
    border-radius: var(--radius-full);
    background: var(--warning-weak);
    padding: 0 6px;
    font-size: 10.5px;
    font-weight: 650;
    letter-spacing: 0.02em;
    text-transform: uppercase;
  }

  .conflict-text {
    color: var(--muted);
    overflow-wrap: anywhere;
  }

  .bundle-sources {
    border-top: 1px solid color-mix(in srgb, var(--border) 70%, transparent);
    padding-top: 8px;
  }

  .bundle-sources summary {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    width: fit-content;
    min-height: 24px;
    cursor: pointer;
    color: var(--muted);
    font-size: 12px;
    font-weight: 600;
    list-style: none;
    user-select: none;
  }

  .bundle-sources summary::-webkit-details-marker {
    display: none;
  }

  .bundle-sources summary:hover,
  .bundle-sources summary:focus-visible {
    color: var(--text);
  }

  .bundle-chevron {
    display: flex;
    color: var(--faint);
    opacity: 0;
    transition: transform var(--transition), opacity var(--transition);
  }

  .bundle-sources summary:hover .bundle-chevron,
  .bundle-sources summary:focus-visible .bundle-chevron {
    opacity: 1;
  }

  @media (hover: none), (pointer: coarse) {
    .bundle-chevron {
      opacity: 1;
    }
  }

  .bundle-sources[open] .bundle-chevron {
    transform: rotate(90deg);
  }

  .source-list {
    display: grid;
    gap: 9px;
    margin: 8px 0 0;
    padding-left: 18px;
  }

  .source-item {
    color: var(--text);
    font-size: 12.5px;
    line-height: 1.45;
    overflow-wrap: anywhere;
  }

  .source-title {
    color: var(--accent-text);
    font-weight: 600;
    text-decoration: none;
  }

  .source-title:hover,
  .source-title:focus-visible {
    text-decoration: underline;
  }

  .source-url {
    margin: 2px 0 0;
    color: var(--faint);
    font: 11px/1.4 var(--font-mono);
    overflow-wrap: anywhere;
  }

  .source-meta {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 8px;
    margin: 3px 0 0;
    color: var(--muted);
    font-size: 11px;
  }

  .source-id {
    color: var(--faint);
    font-family: var(--font-mono);
  }

  .source-excerpt {
    margin: 4px 0 0;
    color: var(--muted);
    font-size: 12px;
    line-height: 1.5;
  }
</style>
