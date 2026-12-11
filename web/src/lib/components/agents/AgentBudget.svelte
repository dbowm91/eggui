<script lang="ts">
  import { manageAgentLifecycle, patchAgent, type AgentTreeNode } from '../../api';
  import { agentBudgetSummary } from '../../agents-console-utils';
  import { formatTokenCount } from '../../bots-state.svelte';

  let { agent, onchanged }: { agent: AgentTreeNode; onchanged?: () => void } = $props();
  let amount = $state('');
  let share = $state('');
  let error = $state('');
  let pending = $state(false);
  const summary = $derived(agentBudgetSummary(agent));
  // A root's budget is the bot ledger, which the PATCH route owns. A child's
  // budget may only be raised by its parent or the owner, and the owner path
  // is the lifecycle route: PATCH deliberately refuses to raise a child, so
  // sending the raise there made this button always fail with 409.
  const isRoot = $derived(agent.parent_agent_id === null);

  async function adjust(direction: 1 | -1): Promise<void> {
    const delta = Math.floor(Number(amount));
    if (!Number.isFinite(delta) || delta <= 0) { error = 'Enter a positive token amount.'; return; }
    const next = Math.max(0, agent.daily_token_budget + direction * delta);
    if (next === agent.daily_token_budget) { error = 'That is already the current allocation.'; return; }
    pending = true;
    error = '';
    try {
      if (!isRoot && direction === 1) {
        await manageAgentLifecycle(agent.id, {
          action: 'budget',
          reason: 'Owner raised the token allocation from the agent console.',
          budget: next
        });
      } else {
        await patchAgent(agent.id, { daily_token_budget: next });
      }
      amount = '';
      onchanged?.();
    } catch (cause) {
      error = cause instanceof Error ? cause.message : 'The token budget could not be changed.';
    } finally { pending = false; }
  }

  async function setShare(): Promise<void> {
    const percent = Number(share);
    if (!Number.isInteger(percent) || percent < 1 || percent > 100) {
      error = 'Enter a whole budget share from 1 to 100 percent.';
      return;
    }
    pending = true;
    error = '';
    try {
      await manageAgentLifecycle(agent.id, {
        action: 'budget',
        reason: 'Owner set the token allocation as a share of the parent allowance.',
        budget_percent: percent
      });
      share = '';
      onchanged?.();
    } catch (cause) {
      error = cause instanceof Error ? cause.message : 'The token budget could not be changed.';
    } finally { pending = false; }
  }
</script>

<section class="agent-budget" aria-labelledby="agent-budget-heading">
  <h3 id="agent-budget-heading">Token budget</h3>
  <dl>
    <div><dt>Allocated</dt><dd>{formatTokenCount(summary.allocated)}</dd></div>
    <div><dt>Spent today</dt><dd>{formatTokenCount(summary.spent)}</dd></div>
    <div><dt>Remaining today</dt><dd>{formatTokenCount(summary.remaining)}</dd></div>
    <div><dt>Budget share</dt><dd>{isRoot ? 'Bot ledger' : agent.budget_percent == null ? 'Absolute allocation' : agent.budget_percent + '% of parent allowance'}</dd></div>
    <div><dt>Allocated to children</dt><dd>{formatTokenCount(summary.childrenAllocated)}</dd></div>
  </dl>
  <label for="budget-adjustment">Adjust allocation</label>
  <div class="budget-actions">
    <input id="budget-adjustment" type="number" min="1" step="1" bind:value={amount} />
    <button class="btn btn--secondary" type="button" disabled={pending || !amount} onclick={() => void adjust(1)}>Raise</button>
    <button class="btn btn--secondary" type="button" disabled={pending || !amount} onclick={() => void adjust(-1)}>Lower</button>
  </div>
  {#if !isRoot}
    <label for="budget-share">Set parent allowance share (%)</label>
    <div class="budget-actions">
      <input id="budget-share" type="number" min="1" max="100" step="1" bind:value={share} />
      <button class="btn btn--secondary" type="button" disabled={pending || !share} onclick={() => void setShare()}>Set share</button>
    </div>
  {/if}
  {#if error}<p role="alert">{error}</p>{/if}
</section>

<style>
  .agent-budget { margin: .75rem 0; }
  .agent-budget h3 { margin-bottom: .35rem; }
  .agent-budget dl { display: flex; flex-wrap: wrap; gap: .75rem 1.5rem; }
  .agent-budget dt { color: var(--muted); font-size: var(--fs-base); }
  .agent-budget dd { margin: .1rem 0 0; }
  .budget-actions { display: flex; flex-wrap: wrap; gap: .5rem; margin-top: .4rem; }
  .budget-actions input { width: 8rem; }
</style>
