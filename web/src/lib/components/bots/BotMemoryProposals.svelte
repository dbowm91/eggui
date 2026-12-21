<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import type { BotRecord, MemoryProposal, MemoryProposalWithExpiry } from '../../api';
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
  const itemErrors = $derived(app.memoryProposalItemErrors(bot.id));
  const selectableProposals = $derived(
    status === 'pending' ? proposals.filter(proposal => proposal.status === 'pending' && !proposalExpired(proposal)) : []
  );
  const selectedProposalIds = $derived(
    selectableProposals.filter(proposal => selectedIds.includes(proposal.id)).map(proposal => proposal.id)
  );
  const allSelected = $derived(
    selectableProposals.length > 0 && selectedProposalIds.length === selectableProposals.length
  );

  let selectedIds = $state<string[]>([]);
  let nowMs = $state(Date.now());
  let countdownTimer: ReturnType<typeof setInterval> | undefined;

  onMount(() => {
    countdownTimer = setInterval(() => { nowMs = Date.now(); }, 60_000);
  });

  onDestroy(() => {
    if (countdownTimer) clearInterval(countdownTimer);
  });

  const filters: { value: MemoryProposal['status']; label: string }[] = [
    { value: 'pending', label: 'Pending' },
    { value: 'applied', label: 'Applied' },
    { value: 'rejected', label: 'Rejected' },
    { value: 'expired', label: 'Expired' }
  ];

  const actionLabel = (action: MemoryProposal['action']) =>
    action === 'promote' ? 'New memory' : action === 'merge' ? 'Merge into a new row' : 'Replace';

  function proposalExpired(proposal: MemoryProposalWithExpiry): boolean {
    return proposal.status === 'expired'
      || (typeof proposal.expires_at_ms === 'number' && proposal.expires_at_ms <= nowMs);
  }

  function expiryLabel(proposal: MemoryProposalWithExpiry): string {
    if (typeof proposal.expires_at_ms !== 'number' || !Number.isFinite(proposal.expires_at_ms)) return '';
    const remaining = proposal.expires_at_ms - nowMs;
    if (remaining <= 0) return 'Expired';
    const minutes = Math.ceil(remaining / 60_000);
    if (minutes < 60) return `Expires in ${minutes}m`;
    const hours = Math.floor(minutes / 60);
    const remainderMinutes = minutes % 60;
    if (hours < 24) return remainderMinutes ? `Expires in ${hours}h ${remainderMinutes}m` : `Expires in ${hours}h`;
    const days = Math.floor(hours / 24);
    const remainderHours = hours % 24;
    return remainderHours ? `Expires in ${days}d ${remainderHours}h` : `Expires in ${days}d`;
  }

  function expiringSoon(proposal: MemoryProposalWithExpiry): boolean {
    return proposal.status === 'pending'
      && typeof proposal.expires_at_ms === 'number'
      && proposal.expires_at_ms > nowMs
      && proposal.expires_at_ms - nowMs <= 24 * 60 * 60 * 1000;
  }

  function selectProposal(id: string, event: Event) {
    const checked = (event.currentTarget as HTMLInputElement).checked;
    selectedIds = checked
      ? Array.from(new Set([...selectedIds, id]))
      : selectedIds.filter(selectedId => selectedId !== id);
  }

  function selectAllProposals(event: Event) {
    selectedIds = (event.currentTarget as HTMLInputElement).checked
      ? selectableProposals.map(proposal => proposal.id)
      : [];
  }

  function changeStatus(nextStatus: MemoryProposal['status']) {
    selectedIds = [];
    void app.loadMemoryProposals(bot.id, nextStatus);
  }

  async function bulkAction(action: 'apply' | 'reject') {
    const ids = [...selectedProposalIds];
    if (!ids.length || busy) return;
    const count = ids.length;
    const protectedCount = action === 'apply'
      ? selectableProposals.filter(proposal => ids.includes(proposal.id) && proposal.requires_owner).length
      : 0;
    const verb = action === 'apply' ? 'Apply' : 'Reject';
    const protectedConfirmation = protectedCount > 0
      ? ` This batch contains ${protectedCount} protected proposal${protectedCount === 1 ? '' : 's'}. As the owner, explicitly confirm that you want to apply these protected changes.`
      : '';
    const confirmed = await confirmDialog.ask({
      title: `${verb} ${count} memory proposal${count === 1 ? '' : 's'}?`,
      message: action === 'apply'
        ? `${count} selected proposal${count === 1 ? '' : 's'} will be applied. Replaced memories remain as superseded rows.${protectedConfirmation}`
        : `${count} selected proposal${count === 1 ? '' : 's'} will be rejected. No memory is changed.`,
      confirmLabel: protectedCount > 0
        ? `Confirm and apply ${count} proposals`
        : `${verb} ${count} proposal${count === 1 ? '' : 's'}`,
      danger: action === 'reject'
    });
    if (!confirmed) return;
    nowMs = Date.now();
    const eligible = new Set(selectableProposals.map(proposal => proposal.id));
    if (ids.some(id => !eligible.has(id))) return;
    const succeeded = action === 'apply'
      ? await app.bulkApplyMemoryProposals(bot.id, ids, protectedCount > 0)
      : await app.bulkRejectMemoryProposals(bot.id, ids);
    if (succeeded) selectedIds = [];
  }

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
        class:btn--secondary={status === filter.value}
        class:btn--ghost={status !== filter.value}
        aria-pressed={status === filter.value}
        data-proposal-filter={filter.value}
        onclick={() => changeStatus(filter.value)}
      >
        {filter.label}
      </button>
    {/each}
  </div>

  {#if status === 'pending' && selectableProposals.length > 0}
    <div class="proposal-bulk-controls">
      <label class="bot-proposal-select">
        <input
          type="checkbox"
          aria-label="Select all unexpired pending proposals"
          checked={allSelected}
          disabled={busy}
          onchange={selectAllProposals}
        />
        <span>Select all {selectableProposals.length} eligible proposals</span>
      </label>
      <span class="hint" aria-live="polite">{selectedProposalIds.length} selected</span>
      <div class="inline-actions">
        <Button
          variant="secondary"
          size="sm"
          label="Apply selected memory proposals"
          disabled={busy || selectedProposalIds.length === 0}
          onclick={() => void bulkAction('apply')}
        >
          {busy ? 'Working…' : `Apply selected (${selectedProposalIds.length})`}
        </Button>
        <Button
          variant="ghost"
          size="sm"
          label="Reject selected memory proposals"
          disabled={busy || selectedProposalIds.length === 0}
          onclick={() => void bulkAction('reject')}
        >
          {busy ? 'Working…' : `Reject selected (${selectedProposalIds.length})`}
        </Button>
      </div>
    </div>
  {/if}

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
            {#if proposal.status === 'pending' && !proposalExpired(proposal)}
              <label class="bot-proposal-select">
                <input
                  type="checkbox"
                  aria-label="Select memory proposal {proposal.title}"
                  checked={selectedProposalIds.includes(proposal.id)}
                  disabled={busy}
                  onchange={(event) => selectProposal(proposal.id, event)}
                />
                <span class="sr-only">Select proposal</span>
              </label>
            {/if}
            <span class="bot-proposal-action">{actionLabel(proposal.action)}</span>
            <span class="badge">{proposal.kind}</span>
            {#if proposal.requires_owner}
              <span class="badge badge--warning" data-proposal-protected>Protected target</span>
            {/if}
            {#if typeof proposal.expires_at_ms === 'number'}
              <span class="badge" class:badge--warning={expiringSoon(proposal) || proposalExpired(proposal)} data-proposal-expiry>
                {expiryLabel(proposal)}
              </span>
            {/if}
            {#if expiringSoon(proposal)}
              <span class="badge badge--warning" data-proposal-expiring-soon>Expiring soon</span>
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
          {#if itemErrors[proposal.id]}
            <p class="alert alert--error" role="alert" data-proposal-item-error>{itemErrors[proposal.id]}</p>
          {/if}
          {#if proposal.status === 'pending' && !proposalExpired(proposal)}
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
          {:else if proposalExpired(proposal)}
            <p class="hint" data-proposal-expired>
              Expired
              {#if proposal.stale_reason}
                · <span data-proposal-stale-reason>{proposal.stale_reason}</span>
              {:else if proposal.status === 'pending'}
                · Refresh the queue to load the stale reason.
              {/if}
            </p>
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

  .proposal-bulk-controls {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }

  .bot-proposal-select {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    cursor: pointer;
  }

  .bot-proposal-select input {
    accent-color: var(--accent);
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
