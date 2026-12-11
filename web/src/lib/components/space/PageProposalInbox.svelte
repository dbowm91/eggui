<script lang="ts">
  import { pageLineDiff, type PageDetail, type PageProposal, type PageRevision } from '../../space-api';

  let {
    page,
    proposals,
    baseRevisions,
    loading = false,
    applyingId = null,
    rejectingId = null,
    error = '',
    onReload,
    onApply,
    onReject
  }: {
    page: PageDetail;
    proposals: PageProposal[];
    baseRevisions: PageRevision[];
    loading?: boolean;
    applyingId?: string | null;
    rejectingId?: string | null;
    error?: string;
    onReload: () => void;
    onApply: (proposalId: string) => Promise<boolean>;
    onReject: (proposalId: string) => Promise<boolean>;
  } = $props();

  let dismissedIds = $state<string[]>([]);
  let dismissedPageId = $state<string | null>(null);
  const visibleProposals = $derived(proposals.filter(proposal => !dismissedIds.includes(proposal.id)));

  $effect(() => {
    if (page.id !== dismissedPageId) {
      dismissedPageId = page.id;
      dismissedIds = [];
    }
  });

  async function reject(proposalId: string) {
    if (await onReject(proposalId)) dismissedIds = [...dismissedIds, proposalId];
  }
</script>

<section class="page-proposals" aria-labelledby="page-proposals-title">
  <div class="page-proposals-heading">
    <h2 id="page-proposals-title">Proposals</h2>
    <button type="button" disabled={loading} onclick={onReload}>{loading ? 'Loading…' : 'Refresh'}</button>
  </div>
  {#if error}<p class="page-proposal-error" role="alert">{error}</p>{/if}
  {#if loading && !visibleProposals.length}
    <p class="page-proposals-muted" role="status">Loading proposals…</p>
  {:else if visibleProposals.length}
    <ol class="page-proposal-list">
      {#each visibleProposals as proposal (proposal.id)}
        {@const base = baseRevisions.find(revision => revision.revision === proposal.base_revision)}
        {@const diff = base ? pageLineDiff(base.body_md, proposal.body_md) : null}
        <li>
          <article aria-label={'Proposal: ' + proposal.title}>
            <h3>{proposal.title}</h3>
            <p class="page-proposal-meta">Based on revision {proposal.base_revision} · {new Date(proposal.created_at_ms).toLocaleString()}</p>
            <p class="page-proposal-rationale">{proposal.rationale || 'No rationale provided.'}</p>
            {#if proposal.created_by_run_id}
              <a class="page-proposal-run" href={'/api/v1/runs/' + encodeURIComponent(proposal.created_by_run_id)} target="_blank" rel="noreferrer">Open run {proposal.created_by_run_id}</a>
            {/if}
            <section class="page-proposal-diff" aria-label={'Diff for proposal ' + proposal.title}>
              <h4>Diff against base revision</h4>
              {#if !base}
                <p class="page-proposals-muted">Base revision {proposal.base_revision} is not available for diffing.</p>
              {:else if diff}
                {#if diff.beforeCut}<p class="page-proposal-cut" role="note">Base revision body was cut at 128 KiB for diffing.</p>{/if}
                {#if diff.afterCut}<p class="page-proposal-cut" role="note">Proposal body was cut at 128 KiB for diffing.</p>{/if}
                {#if diff.outputCapped}<p class="page-proposal-cut" role="note">Diff output was capped at 2,000 changed lines for performance.</p>{/if}
                {#if diff.lines.length}
                  <ul class="page-diff-lines" aria-label="Proposal diff">
                    {#each diff.lines as line, index (line.kind + '-' + index)}
                      <li class={'page-diff-line page-diff-line--' + line.kind}>
                        <span>{line.kind === 'added' ? 'Added' : 'Removed'}</span><code>{line.text || ' '}</code>
                      </li>
                    {/each}
                  </ul>
                {:else}<p class="page-proposals-muted">No line changes.</p>{/if}
              {/if}
            </section>
            {#if proposal.status === 'pending'}
              <div class="page-proposal-actions">
                <button type="button" disabled={proposal.base_revision !== page.revision || applyingId === proposal.id || rejectingId !== null} title={proposal.base_revision !== page.revision ? 'This proposal is based on an older page revision.' : undefined} onclick={() => void onApply(proposal.id)}>
                  {applyingId === proposal.id ? 'Applying…' : 'Apply'}
                </button>
                <button type="button" disabled={rejectingId === proposal.id || applyingId !== null} onclick={() => void reject(proposal.id)}>
                  {rejectingId === proposal.id ? 'Rejecting…' : 'Reject'}
                </button>
              </div>
            {/if}
          </article>
        </li>
      {/each}
    </ol>
  {:else}
    <p class="page-proposals-muted">No pending proposals.</p>
  {/if}
</section>

<style>
  .page-proposals { min-width: 0; padding: .75rem; border: 1px solid var(--border, rgba(127,127,127,.24)); border-radius: .55rem; }
  .page-proposals-heading { display: flex; align-items: center; justify-content: space-between; gap: .5rem; }
  .page-proposals h2 { margin: 0; font-size: var(--fs-lg); }
  .page-proposals h3 { margin: .1rem 0 .3rem; font-size: var(--fs-base); }
  .page-proposal-diff h4 { margin: .55rem 0 .3rem; font-size: var(--fs-md); }
  .page-proposals-heading button, .page-proposal-actions button { border: 1px solid var(--border, rgba(127,127,127,.3)); border-radius: .35rem; padding: .3rem .5rem; color: inherit; background: var(--surface-hover, transparent); cursor: pointer; }
  .page-proposals button:disabled { opacity: .55; cursor: not-allowed; }
  .page-proposals-muted, .page-proposal-meta { color: var(--text-muted, #888); font-size: var(--fs-md); }
  .page-proposal-list { display: grid; gap: .75rem; max-height: 30rem; overflow: auto; margin: .55rem 0 0; padding: 0; list-style: none; }
  .page-proposal-list article { padding: .6rem; border: 1px solid var(--border, rgba(127,127,127,.2)); border-radius: .4rem; }
  .page-proposal-meta, .page-proposal-rationale { margin: .2rem 0; }
  .page-proposal-run { display: inline-block; margin-top: .2rem; color: inherit; font-size: var(--fs-md); }
  .page-proposal-diff { margin-top: .3rem; }
  .page-proposal-cut, .page-proposal-error { color: var(--danger, #b33); font-size: var(--fs-md); }
  .page-proposal-actions { display: flex; gap: .4rem; margin-top: .55rem; }
  .page-diff-lines { display: grid; gap: .15rem; margin: 0; padding: 0; list-style: none; }
  .page-diff-line { display: grid; grid-template-columns: 4rem minmax(0, 1fr); gap: .35rem; padding: .15rem .25rem; overflow-wrap: anywhere; font-size: var(--fs-md); }
  .page-diff-line code { white-space: pre-wrap; }
  .page-diff-line--added { background: color-mix(in srgb, #268b48 12%, transparent); }
  .page-diff-line--removed { background: color-mix(in srgb, #c43e3e 12%, transparent); text-decoration: line-through; }
</style>
