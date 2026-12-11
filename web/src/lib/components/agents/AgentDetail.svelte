<script lang="ts">
  import type { AgentDetail as AgentDetailRecord, AgentTreeNode, OwnerLifecycleRequest } from '../../api';
  import { agentsState } from '../../agents-state.svelte';
  import { formatAbsoluteTimestamp } from '../../format';
  import { app } from '../../app-state.svelte';
  import { formatTokenCount } from '../../bots-state.svelte';
  import AgentBudget from './AgentBudget.svelte';
  import AgentGrants from './AgentGrants.svelte';
  import AgentTools from './AgentTools.svelte';
  import AgentLifecycle from './AgentLifecycle.svelte';
  import AgentMessages from './AgentMessages.svelte';
  import AgentNotes from './AgentNotes.svelte';

  let { detail, tree, viewerAgentId, autonomous }: { detail: AgentDetailRecord; tree: AgentTreeNode[]; viewerAgentId: string; autonomous?: boolean } = $props();
  const agent = $derived(detail.agent);
  const workspace = $derived(detail.workspace);
  const toolPolicy = $derived(detail.tool_policy);

  function openWorkspace(event: MouseEvent): void {
    const trigger = event.currentTarget instanceof HTMLElement ? event.currentTarget : null;
    if (workspace.id) app.openCodingWorkspace(workspace.id, trigger);
    else app.openCodingWorkspaceManager(trigger);
  }

  function act(input: OwnerLifecycleRequest): Promise<void> {
    if (input.action === 'pause') return agentsState.transitionAgent(agent.id, 'pause');
    if (input.action === 'activate' || input.action === 'resume') return agentsState.transitionAgent(agent.id, 'resume');
    if (input.action === 'archive') return agentsState.transitionAgent(agent.id, 'archive');
    return agentsState.manageLifecycle(agent.id, input);
  }
  function refresh(): void { void agentsState.load(agent.id); }
</script>

<section class="agent-detail" aria-labelledby="agent-detail-heading">
  <div class="agent-detail-heading">
    <h2 id="agent-detail-heading">Agent overview</h2>
    <span class="agent-state" data-state={agent.superseded_by ? 'superseded' : agent.state}>{agent.superseded_by ? 'superseded' : agent.state}</span>
    {#if autonomous !== undefined}<span class="autonomy-badge" data-autonomous={autonomous}>{autonomous ? 'Autonomous' : 'Owner-directed'}</span>{/if}
  </div>
  <dl class="agent-metrics">
    <div><dt>Identity</dt><dd>{agent.name} · {agent.kind} · {agent.lifetime}</dd></div>
    <div><dt>Parent</dt><dd>{agent.parent_agent_id ?? 'Root agent'}</dd></div>
    <div><dt>Activity</dt><dd>{agent.state === 'active' ? 'Active' : agent.state === 'paused' ? 'Paused' : agent.state}</dd></div>
    <div><dt>Active group</dt><dd>{agent.active_group?.title ?? 'None'}</dd></div>
    <div><dt>Unread messages</dt><dd>{agent.unread_count ?? 0}</dd></div>
    <div><dt>Last activity</dt><dd>{agent.last_activity_at_ms ? formatAbsoluteTimestamp(agent.last_activity_at_ms) : 'No activity recorded'}</dd></div>
    <div><dt>Slots</dt><dd>{agent.slots_used} used of {agent.slot_budget} · {agent.slots_available} available</dd></div>
    <div><dt>Daily token budget</dt><dd>{formatTokenCount(agent.daily_token_budget)}</dd></div>
  </dl>

  <section class="agent-workspace" aria-labelledby="agent-workspace-heading">
    <h3 id="agent-workspace-heading">Workspace</h3>
    <dl>
      <div><dt>Mode</dt><dd>{workspace.mode}</dd></div>
      <div><dt>Tree</dt><dd>{workspace.title ?? 'No workspace assigned'}</dd></div>
      <div><dt>State</dt><dd>{workspace.state ?? (workspace.mode === 'none' ? 'Unavailable' : 'Not allocated')}</dd></div>
    </dl>
    <button class="btn btn--secondary" type="button" onclick={openWorkspace}>{workspace.id ? 'Manage workspace' : 'Open workspace manager'}</button>
  </section>

  {#if detail.delegation_refusals.length > 0}
    <section class="agent-refusals" aria-labelledby="agent-refusals-heading">
      <h3 id="agent-refusals-heading">Recent delegation refusals</h3>
      <p class="agent-refusals-note">A refusal is not a dead end. Retry with a larger share, or escalate to the level that can fund it, rather than dropping the item.</p>
      <ol>
        {#each detail.delegation_refusals as refusal}
          <li>
            <span class="refusal-title">{refusal.requested_title}</span>
            <span class="refusal-reason">{refusal.reason_code}</span>
            <span class="refusal-detail">{refusal.detail}</span>
          </li>
        {/each}
      </ol>
    </section>
  {/if}

  <AgentLifecycle {agent} {tree} pending={agentsState.actionPending} onaction={act} />
  <AgentBudget {agent} onchanged={refresh} />
  <AgentTools {agent} policy={toolPolicy} onchanged={refresh} />
  <AgentGrants agentId={agent.id} />
  <AgentMessages agentId={agent.id} {viewerAgentId} />
  <AgentNotes {agent} {viewerAgentId} />
</section>

<style>
  .agent-detail { margin: 1rem 0; padding: 1rem; border: 1px solid var(--border, #d5d5d5); border-radius: .75rem; }
  .agent-detail-heading { display: flex; align-items: center; flex-wrap: wrap; gap: .65rem; }
  .agent-detail-heading h2 { margin: 0 0 .75rem; }
  .agent-state, .autonomy-badge { display: inline-block; padding: .15rem .5rem; border: 1px solid currentColor; border-radius: 999px; font-size: var(--fs-base); }
  .autonomy-badge[data-autonomous='true'] { color: var(--success, #26734d); }
  .autonomy-badge[data-autonomous='false'] { color: var(--muted); }
  .agent-metrics { display: grid; grid-template-columns: repeat(auto-fit, minmax(11rem, 1fr)); gap: .65rem 1rem; margin: .85rem 0 0; }
  .agent-metrics div { min-width: 0; }
  .agent-metrics dt { color: var(--muted); font-size: var(--fs-base); }
  .agent-metrics dd { margin: .15rem 0 0; overflow-wrap: anywhere; }
  .agent-workspace { margin: .9rem 0; padding: .75rem; border: 1px solid var(--border, #d5d5d5); border-radius: .5rem; }
  .agent-workspace h3 { margin: 0 0 .5rem; font-size: var(--fs-xl); }
  .agent-workspace dl { display: flex; flex-wrap: wrap; gap: .5rem 1.25rem; margin: 0 0 .65rem; }
  .agent-workspace dl div { min-width: 8rem; }
  .agent-workspace dt { color: var(--muted); font-size: var(--fs-base); }
  .agent-workspace dd { margin: .1rem 0 0; }
  .agent-workspace button { min-height: 2rem; }
</style>
