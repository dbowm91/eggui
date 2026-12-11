<script lang="ts">
  import type { BotRecord, MemoryProposal } from '../../api';
  import { app } from '../../app-state.svelte';
  import { confirmDialog } from '../../confirm.svelte';
  import { formatAbsoluteTimestamp } from '../../format';
  import Button from '../ui/Button.svelte';

  // Bots M013: the owner's review queue. A dream or a wake proposes; only this
  // panel applies. Nothing here writes memory by itself.
  let { bot }: { bot: BotRecord } = $props();

  const list = $derived(app.memoryProposals(bot.id));
  const status = $derived(app.memoryProposalStatus(bot.id));
  const loading = $derived(app.memoryProposalsLoading(bot.id));
  const error = $derived(app.memoryProposalsError(bot.id));
  const busy = $derived(app.botActionBusy === bot.id);
  const pendingCount = $derived(list?.pending ?? 0);
  const proposals = $derived(list?.proposals ?? []);

  const filters: { value: MemoryProposal['status']; label: string }[] = [
    { value: 'pending', label: 'Pending' },
    { value: 'applied', label: 'Applied' },
    { value: 'rejected', label: 'Rejected' },
    { value: 'expired', label: 'Expired' }
  ];

  const actionLabel = (action: MemoryProposal['action']) =>
    action === 'promote' ? 'New memory' : action === 'merge' ? 'Merge into a new row' : 'Replace';

  async function apply(proposal: MemoryProposal) {
    if (proposal.requires_owner) {
      const confirmed = await confirmDialog.ask({
        title: 'Replace a protected memory?',
        message:
          'This memory is owner-written, pinned, sensitive, or backed by the owner\'s own words. Applying the proposal keeps the old row as superseded and adds the new one. Nothing is deleted.',
        confirmLabel: 'Apply anyway',
        danger: true
      });
      if (!confirmed) return;
    }
    await app.applyMemoryProposal(bot.id, proposal.id, proposal.requires_owner);
  }

  async function reject(proposal: MemoryProposal) {
    await app.rejectMemoryProposal(bot.id, proposal.id);
  }
</script>

<section class="bot-proposals" aria-label="Memory proposals for {bot.name}" data-bot-proposals={bot.id}>
  <div class="bot-proposals-head">
    <h5>Memory proposals</h5>
    <span class="badge" class:badge--accent={pendingCount > 0}>
      {pendingCount} pending
    </span>
  </div>
  <p class="hint">
    A dream or a wake can propose a memory change. It never writes one: you apply or reject it here,
    and applying adds a new row and keeps the old one as superseded.
  </p>

  <div class="bot-proposals-filters" role="group" aria-label="Proposal status">
    {#each filters as filter (filter.value)}
      <button
        type="button"
        class="btn btn--sm"
        class:btn--ghost={status !== filter.value}
        aria-pressed={status === filter.value}
        data-proposal-filter={filter.value}
        onclick={() => void app.loadMemoryProposals(bot.id, filter.value)}
      >
        {filter.label}
      </button>
    {/each}
  </div>

  {#if error}
    <p class="error-text" role="alert">{error}</p>
  {/if}
  {#if loading && !list}
    <p class="hint">Loading memory proposals…</p>
  {:else if proposals.length === 0}
    <p class="hint">
      {status === 'pending' ? 'No memory proposals are waiting for review.' : `No ${status} proposals.`}
    </p>
  {:else}
    <ul class="bot-proposals-list">
      {#each proposals as proposal (proposal.id)}
        <li class="bot-proposal" data-proposal-id={proposal.id} data-proposal-status={proposal.status}>
          <div class="bot-proposal-head">
            <span class="bot-proposal-action">{actionLabel(proposal.action)}</span>
            <span class="badge">{proposal.kind}</span>
            {#if proposal.requires_owner}
              <span class="badge badge--warning" data-proposal-protected>Protected target</span>
            {/if}
            <span class="hint">{formatAbsoluteTimestamp(proposal.created_at_ms)}</span>
          </div>
          <p class="bot-proposal-title">{proposal.title}</p>
          <p class="bot-proposal-content">{proposal.content}</p>
          {#if proposal.target_memory_id}
            <div class="bot-proposal-target">
              <span class="hint">Replaces</span>
              <span class="bot-proposal-target-title">
                {proposal.target_title ?? proposal.target_memory_id}
              </span>
              {#if proposal.target_content}
                <p class="hint">{proposal.target_content}</p>
              {/if}
            </div>
          {/if}
          <blockquote class="bot-proposal-quote" data-proposal-quote>
            {proposal.evidence_quote}
          </blockquote>
          <p class="hint">
            {proposal.evidence_role === 'owner' ? 'Owner evidence' : 'Assistant evidence'}
            {#if proposal.evidence_message_id}
              · message {proposal.evidence_message_id.slice(0, 8)}
            {/if}
            · {proposal.rationale}
          </p>
          {#if proposal.status === 'pending'}
            <div class="inline-actions">
              <Button
                variant="secondary"
                size="sm"
                label="Apply memory proposal {proposal.title}"
                disabled={busy}
                onclick={() => void apply(proposal)}
              >
                {busy ? 'Applying…' : 'Apply'}
              </Button>
              <Button
                variant="ghost"
                size="sm"
                label="Reject memory proposal {proposal.title}"
                disabled={busy}
                onclick={() => void reject(proposal)}
              >
                Reject
              </Button>
            </div>
          {:else}
            <p class="hint" data-proposal-resolved>
              {proposal.status}
              {#if proposal.resolution_note}· {proposal.resolution_note}{/if}
            </p>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .bot-proposals {
    display: grid;
    gap: 8px;
    min-width: 0;
    border-top: 1px solid var(--border);
    padding-top: 8px;
  }

  .bot-proposals-head {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .bot-proposals-head h5 {
    margin: 0;
    font-size: var(--fs-md);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .bot-proposals-filters {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .bot-proposals-list {
    display: grid;
    gap: 10px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .bot-proposal {
    display: grid;
    gap: 6px;
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 10px;
    min-width: 0;
  }

  .bot-proposal-head {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
  }

  .bot-proposal-action {
    font-size: var(--fs-md);
    font-weight: 600;
  }

  .bot-proposal-title,
  .bot-proposal-content {
    margin: 0;
    overflow-wrap: anywhere;
  }

  .bot-proposal-title {
    font-weight: 600;
  }

  .bot-proposal-target {
    display: grid;
    gap: 2px;
    border-left: 2px solid var(--border);
    padding-left: 8px;
    min-width: 0;
  }

  .bot-proposal-target-title {
    font-size: var(--fs-base);
    overflow-wrap: anywhere;
  }

  .bot-proposal-quote {
    margin: 0;
    border-left: 2px solid var(--accent);
    padding-left: 8px;
    color: var(--muted);
    font-size: var(--fs-md);
    overflow-wrap: anywhere;
  }
</style>
