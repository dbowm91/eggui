<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { agentsState } from '../../agents-state.svelte';
  import AgentDetail from './AgentDetail.svelte';
  import AgentMemoryPanel from './AgentMemoryPanel.svelte';
  import AgentTree from './AgentTree.svelte';
  import { getAgentActivity, listAgentTeams, type AgentActivityEntry, type AgentTeam, type AgentTreeNode } from '../../api';
  import type { RootQueueRow } from '../../agents-state.svelte';
  import { formatTokenCount } from '../../bots-state.svelte';
  import { formatAbsoluteTimestamp } from '../../format';
  import { flattenAgentTree, queueDecisionRows, restorableAgents } from '../../agents-console-utils';

  type AgentsTab = 'teams' | 'agents' | 'memory' | 'activity';
  const tabs: { id: AgentsTab; label: string }[] = [
    { id: 'teams', label: 'Teams' }, { id: 'agents', label: 'Agents' },
    { id: 'memory', label: 'Memory' }, { id: 'activity', label: 'Activity' }
  ];
  let { agentId = null }: { agentId?: string | null } = $props();
  let activeTab = $state<AgentsTab>('teams');
  let teams = $state<AgentTeam[]>([]);
  let teamsLoading = $state(false);
  let teamsError = $state('');
  let memoryAgentId = $state('');
  let activityAgentId = $state('');
  let activityEntries = $state<AgentActivityEntry[]>([]);
  let activityLoading = $state(false);
  let activityError = $state('');
  $effect(() => {
    const id = agentId;
    untrack(() => void agentsState.load(id ?? null));
  });
  $effect(() => {
    const id = agentId;
    activeTab = id ? 'agents' : 'teams';
    memoryAgentId = '';
    activityAgentId = id ?? '';
  });

  const roots = $derived(agentId && agentsState.detail ? [agentsState.detail.agent] : agentsState.tree);
  const detail = $derived(agentsState.detail);
  const agentChoices = $derived(flattenAgentTree(agentsState.tree));
  const memoryViewerId = $derived(detail ? rootFor(detail.agent.id) ?? detail.agent.id : '');
  const selectedMemoryAgent = $derived(agentChoices.find(node => node.id === memoryAgentId) ?? null);
  const detailAutonomous = $derived(detail ? teams.find(team => team.root_agent_id === (rootFor(detail.agent.id) ?? detail.agent.id))?.autonomous : undefined);
  const queueRows = $derived(queueDecisionRows(agentsState.ownerQueueRows));
  const restorable = $derived(restorableAgents(agentsState.tree));

  $effect(() => {
    const choices = agentChoices;
    if (!choices.length) return;
    const currentAgent = agentId && choices.some(node => node.id === agentId) ? agentId : null;
    const rootId = currentAgent ? rootFor(currentAgent) ?? currentAgent : choices.find(node => node.kind === 'main')?.id ?? choices[0].id;
    if (!choices.some(node => node.id === memoryAgentId)) memoryAgentId = rootId;
    const activityDefault = currentAgent ?? choices.find(node => node.kind === 'main')?.id ?? choices[0].id;
    if (!choices.some(node => node.id === activityAgentId)) activityAgentId = activityDefault;
  });

  $effect(() => {
    const tab = activeTab;
    const selected = activityAgentId;
    if (tab !== 'activity' || !selected) return;
    let current = true;
    activityLoading = true;
    activityError = '';
    void getAgentActivity(selected).then(response => {
      if (current) activityEntries = [...response.entries].sort((a, b) => b.at_ms - a.at_ms);
    }).catch(cause => {
      if (current) activityError = cause instanceof Error ? cause.message : 'Agent activity could not be loaded.';
    }).finally(() => {
      if (current) activityLoading = false;
    });
    return () => { current = false; };
  });

  onMount(() => {
    void refreshTeams();
    const refresh = () => {
      if (document.visibilityState === 'visible') {
        void agentsState.load(agentId ?? null);
        void refreshTeams();
      }
    };
    const visibility = () => { if (document.visibilityState === 'visible') refresh(); };
    window.addEventListener('focus', refresh);
    document.addEventListener('visibilitychange', visibility);
    const timer = setInterval(refresh, 60_000);
    return () => {
      window.removeEventListener('focus', refresh);
      document.removeEventListener('visibilitychange', visibility);
      clearInterval(timer);
    };
  });

  async function refreshTeams(): Promise<void> {
    teamsLoading = true;
    teamsError = '';
    try { teams = (await listAgentTeams()).teams; }
    catch (cause) { teamsError = cause instanceof Error ? cause.message : 'Agent teams could not be loaded.'; }
    finally { teamsLoading = false; }
  }

  function onTabKeydown(event: KeyboardEvent): void {
    const current = (event.target as HTMLElement).getAttribute('data-tab') as AgentsTab | null;
    const index = tabs.findIndex(tab => tab.id === current);
    if (index < 0) return;
    let next = index;
    if (event.key === 'ArrowRight') next = (index + 1) % tabs.length;
    else if (event.key === 'ArrowLeft') next = (index + tabs.length - 1) % tabs.length;
    else if (event.key === 'Home') next = 0;
    else if (event.key === 'End') next = tabs.length - 1;
    else return;
    event.preventDefault();
    activeTab = tabs[next].id;
    document.getElementById('agents-tab-' + tabs[next].id)?.focus();
  }

  function inspectActivity(id: string): void {
    activityAgentId = id;
    activeTab = 'activity';
  }

  function rootFor(id: string): string | null {
    return agentsState.tree.find(root => flattenAgentTree([root]).some(node => node.id === id))?.id ?? null;
  }
  function queueItemTitle(row: RootQueueRow): string {
    const group = agentsState.groupDetails.find(candidate => candidate.group.id === row.item.group_id);
    return group?.items.find(item => item.id === row.item.item_id)?.title ?? row.item.group_title ?? 'Owner request';
  }
  function rootName(rootAgentId: string): string {
    return agentsState.tree.find(node => node.id === rootAgentId)?.name ?? 'Root agent';
  }
</script>

<svelte:head>
  <meta name="description" content="Manage the local agent hierarchy, owner queue, lifecycle, and verified work." />
</svelte:head>

<main class="agents-page" aria-labelledby="agents-heading">
  <header class="agents-header">
    {#if agentId}<a class="agents-back" href="#/agents">All agents</a>{/if}
    <h1 id="agents-heading">{agentId ? detail?.agent.name ?? 'Agent' : 'Agents'}</h1>
    <p>The agent hierarchy, slot allocation, budgets, active work, and the agents you can bring back.</p>
  </header>

  {#if agentsState.error}
    <section class="agents-error" role="alert"><p>{agentsState.error}</p><button class="btn btn--secondary" type="button" onclick={() => void agentsState.load(agentId ?? null)}>Retry</button></section>
  {:else if agentsState.loading}
    <p class="agents-loading" role="status" aria-live="polite">Loading agents…</p>
  {:else if !agentId && roots.length === 0}
    <section class="agents-empty" aria-labelledby="agents-empty-heading"><h2 id="agents-empty-heading">No agents yet</h2><p>Create a bot to establish a root agent. Its agent tree will appear here.</p></section>
  {:else if agentId && !detail}
    <section class="agents-empty" aria-labelledby="agent-missing-heading"><h2 id="agent-missing-heading">Agent unavailable</h2><p>This agent may have been archived or removed.</p></section>
  {:else}
    <div class="agents-tablist" role="tablist" aria-label="Agent console" tabindex="-1" onkeydown={onTabKeydown}>
      {#each tabs as tab (tab.id)}
        <button id={'agents-tab-' + tab.id} type="button" role="tab" data-tab={tab.id} aria-selected={activeTab === tab.id} aria-controls={'agents-panel-' + tab.id} tabindex={activeTab === tab.id ? 0 : -1} onclick={() => (activeTab = tab.id)}>{tab.label}</button>
      {/each}
    </div>

    <div id="agents-panel-teams" class="agents-tabpanel" role="tabpanel" aria-labelledby="agents-tab-teams" tabindex="0" hidden={activeTab !== 'teams'}>
      {#if teamsLoading && !teams.length}<p class="agents-loading" role="status">Loading teams…</p>
      {:else if teamsError}<section class="agents-error" role="alert"><p>{teamsError}</p><button class="btn btn--secondary" type="button" onclick={() => void refreshTeams()}>Retry</button></section>
      {:else if !teams.length}<p class="agents-muted">No agent teams are available.</p>
      {:else}
        <ul class="team-list" aria-label="Main bot teams">
          {#each teams as team (team.root_agent_id)}
            <li>
              <article class="team-card">
                <header class="team-card-heading">
                  <div><h2><a href={'#/agents/' + encodeURIComponent(team.root_agent_id)}>{team.bot_name ?? team.root_name}</a></h2><p>Root agent: <a href={'#/agents/' + encodeURIComponent(team.root_agent_id)}>{team.root_name}</a> · {team.state}</p></div>
                  <span class="autonomy-badge" data-autonomous={team.autonomous}>{team.autonomous ? 'Autonomous' : 'Owner-directed'}</span>
                </header>
                <dl class="team-metrics">
                  <div><dt>Slots</dt><dd>{team.slots_used} used of {team.slot_budget} · {Math.max(0, team.slot_budget - team.slots_used)} available</dd></div>
                  <div><dt>Daily token budget</dt><dd>{formatTokenCount(team.spent_tokens_today)} spent of {formatTokenCount(team.daily_token_budget)}</dd></div>
                </dl>
                <section class="team-subsection" aria-labelledby={'team-leads-' + team.root_agent_id}>
                  <h3 id={'team-leads-' + team.root_agent_id}>Group leads</h3>
                  {#if team.leads.length}
                    <ul>{#each team.leads as lead (lead.id)}<li><a href={'#/agents/' + encodeURIComponent(lead.id)}>{lead.name}</a><span>{lead.kind} · {lead.state}</span><small>{lead.group_title ?? 'No task group'} · {lead.members} members · {lead.open_items} open items</small></li>{/each}</ul>
                  {:else}<p class="agents-muted">No group leads.</p>{/if}
                </section>
                <section class="team-subsection" aria-labelledby={'team-groups-' + team.root_agent_id}>
                  <h3 id={'team-groups-' + team.root_agent_id}>Task groups</h3>
                  {#if team.groups.length}
                    <ul>{#each team.groups as group (group.id)}<li><div class="team-group-heading"><a href={'#/groups/' + encodeURIComponent(group.id)}><strong>{group.title}</strong></a><span class="agent-state" data-state={group.state}>{group.state}</span></div><p>{group.goal}</p><small>{group.item_count} items · {group.open_items} open{#if group.lead_agent_id} · Lead: <a href={'#/agents/' + encodeURIComponent(group.lead_agent_id)}>{team.agents.find(agent => agent.id === group.lead_agent_id)?.name ?? 'View agent'}</a>{/if}</small></li>{/each}</ul>
                  {:else}<p class="agents-muted">No task groups.</p>{/if}
                </section>
                <section class="team-subsection" aria-labelledby={'team-agents-' + team.root_agent_id}>
                  <h3 id={'team-agents-' + team.root_agent_id}>Agents</h3>
                  {#if team.agents.length}
                    <ul>{#each team.agents as agent (agent.id)}<li><a href={'#/agents/' + encodeURIComponent(agent.id)}>{agent.name}</a><span>{agent.kind} · {agent.state} · {agent.slots_used} of {agent.slot_budget} slots used</span></li>{/each}</ul>
                  {:else}<p class="agents-muted">No agents in this team.</p>{/if}
                </section>
                <div class="team-card-actions">
                  <button class="btn btn--secondary btn--sm team-card-action" type="button" onclick={() => inspectActivity(team.root_agent_id)}>View root activity</button>
                </div>
              </article>
            </li>
          {/each}
        </ul>
      {/if}
    </div>

    <div id="agents-panel-agents" class="agents-tabpanel" role="tabpanel" aria-labelledby="agents-tab-agents" tabindex="0" hidden={activeTab !== 'agents'}>
      {#if agentId && detail}
        <AgentDetail {detail} tree={agentsState.tree} viewerAgentId={memoryViewerId} autonomous={detailAutonomous} />
        <section class="agent-groups" aria-labelledby="agent-groups-heading">
          <h2 id="agent-groups-heading">Task groups</h2>
          {#if detail.groups.length}
            <ul class="agent-group-list">
              {#each detail.groups as group (group.id)}
                {@const taskGroup = agentsState.groupDetails.find(candidate => candidate.group.id === group.id)}
                <li class="agent-group-card">
                  <div class="agent-group-heading"><a href={'#/groups/' + encodeURIComponent(group.id)}><strong>{group.title}</strong></a><span class="agent-state" data-state={group.state}>{group.state}</span></div>
                  <p>{group.goal}</p>
                  {#if taskGroup?.items.length}<ul class="agent-task-items" aria-label={'Work items in ' + group.title}>{#each taskGroup.items as item (item.id)}<li><span>{item.title}</span><span class="verification-badge" data-verification={item.waived_by_owner ? 'waived' : item.verification}>{item.waived_by_owner ? 'waived' : item.verification}</span></li>{/each}</ul>{/if}
                </li>
              {/each}
            </ul>
          {:else}<p class="agents-muted">No task groups.</p>{/if}
        </section>
        <AgentMemoryPanel agentId={detail.agent.id} viewerAgentId={memoryViewerId} idPrefix="agent-detail-memory" />
      {/if}
      <AgentTree {roots} {agentId} heading={agentId ? 'Children' : 'Agent hierarchy'} />
      {#if restorable.length}
        <section class="retired-agents" aria-labelledby="retired-agents-heading">
          <div class="owner-queue-title"><h2 id="retired-agents-heading">Retired agents</h2></div>
          <p class="agents-muted">A retired bot or an archived agent keeps its memory, notes and history. Restoring one brings it back into the hierarchy.</p>
          <ul class="retired-agent-list">
            {#each restorable as node (node.id)}
              <li class="retired-agent-row">
                <div class="retired-agent-copy">
                  <div class="owner-queue-heading">
                    <strong>{node.name}</strong>
                    <span class="agent-kind">{node.kind === 'main' ? 'retired bot' : node.kind}</span>
                    <span class="agent-state" data-state={node.state}>{node.state}</span>
                  </div>
                  <small>Root: {rootName(rootFor(node.id) ?? node.id)}</small>
                </div>
                <button class="btn btn--secondary" type="button" disabled={agentsState.actionPending} aria-label={'Restore ' + node.name} onclick={() => void agentsState.restoreAgent(node.id)}>Restore</button>
              </li>
            {/each}
          </ul>
        </section>
      {/if}
    </div>

    <div id="agents-panel-memory" class="agents-tabpanel" role="tabpanel" aria-labelledby="agents-tab-memory" tabindex="0" hidden={activeTab !== 'memory'}>
      <div class="agent-picker">
        <label for="memory-agent-picker">Agent memory</label>
        <select id="memory-agent-picker" value={memoryAgentId} onchange={event => (memoryAgentId = event.currentTarget.value)}>
          {#each agentChoices as node (node.id)}<option value={node.id}>{' '.repeat(node.depth * 2)}{node.name} · {node.kind}</option>{/each}
        </select>
      </div>
      {#if activeTab === 'memory' && selectedMemoryAgent}<AgentMemoryPanel agentId={selectedMemoryAgent.id} viewerAgentId={rootFor(selectedMemoryAgent.id) ?? selectedMemoryAgent.id} idPrefix="agent-picked-memory" />
      {:else}<p class="agents-muted">No agent memory is available.</p>{/if}
    </div>

    <div id="agents-panel-activity" class="agents-tabpanel" role="tabpanel" aria-labelledby="agents-tab-activity" tabindex="0" hidden={activeTab !== 'activity'}>
      <div class="agent-picker">
        <label for="activity-agent-picker">Agent activity</label>
        <select id="activity-agent-picker" value={activityAgentId} onchange={event => (activityAgentId = event.currentTarget.value)}>
          {#each agentChoices as node (node.id)}<option value={node.id}>{' '.repeat(node.depth * 2)}{node.name} · {node.kind}</option>{/each}
        </select>
      </div>
      {#if activityLoading}<p role="status">Loading activity…</p>
      {:else if activityError}<p role="alert">{activityError}</p>
      {:else if activityEntries.length}
        <ol class="activity-list">
          {#each activityEntries as entry (entry.id)}
            <li><div class="activity-heading"><span class="activity-kind" data-kind={entry.kind}>{entry.kind}</span><time datetime={new Date(entry.at_ms).toISOString()}>{formatAbsoluteTimestamp(entry.at_ms)}</time></div><p>{entry.summary}</p>{#if entry.detail}<p class="agents-muted">{entry.detail}</p>{/if}</li>
          {/each}
        </ol>
      {:else}<p class="agents-muted">No activity recorded for this agent.</p>{/if}
    </div>
  {/if}

  {#if agentsState.tree.length > 0}
    <section class="owner-queue" aria-labelledby="owner-queue-heading">
      <div class="owner-queue-title">
        <h2 id="owner-queue-heading">Owner queue</h2>
        <div class="owner-queue-links">
          <a href="#/queue">Open owner queue</a>
          <a href="#/tasks">View all work items</a>
        </div>
      </div>
      {#if queueRows.length}
        <ul class="owner-queue-list">
          {#each queueRows as row (row.rootAgentId + ':' + row.item.kind + ':' + row.item.id)}
            {@const title = queueItemTitle(row)}
            <li class="owner-queue-row">
              <div class="owner-queue-copy">
                <div class="owner-queue-heading"><span class="queue-kind">{row.item.kind}</span><strong>{title}</strong></div>
                <p><span>Group:</span> {row.item.group_title ?? 'No task group'}</p>
                <p class="owner-queue-reason">{row.item.reason}</p>
                <small>Root: {rootName(row.rootAgentId)}</small>
                <time datetime={new Date(row.item.created_at_ms).toISOString()}>{formatAbsoluteTimestamp(row.item.created_at_ms)}</time>
              </div>
              {#if (row.item.kind === 'work_review' || row.item.kind === 'work_blocked') && row.item.item_id}
                <button class="btn btn--secondary" type="button" disabled={agentsState.actionPending} aria-label={'Waive ' + title} onclick={() => void agentsState.waiveQueueItem(row.item.item_id!)}>Waive</button>
              {/if}
            </li>
          {/each}
        </ul>
      {:else}<p class="agents-muted">No items need owner attention.</p>{/if}
    </section>
  {/if}
</main>

<style>
  .agents-page { width: min(100%, 70rem); margin: 0 auto; padding: 1.5rem clamp(1rem, 4vw, 3rem) 3rem; }
  .agents-header { margin-bottom: 1.5rem; }
  .agents-header h1 { margin: .25rem 0; }
  .agents-header p, .agents-muted { color: var(--muted); }
  .agents-back { display: inline-block; margin-bottom: .5rem; }
  .agents-tablist { display: flex; gap: .25rem; overflow-x: auto; border-bottom: 1px solid var(--border, #d5d5d5); }
  .agents-tablist [role='tab'] { flex: 0 0 auto; padding: .65rem .9rem; border: 0; border-bottom: 3px solid transparent; background: transparent; color: inherit; font: inherit; cursor: pointer; }
  .agents-tablist [role='tab'][aria-selected='true'] { border-bottom-color: var(--accent, #2663eb); font-weight: 600; }
  .agents-tablist [role='tab']:focus-visible, .agents-tabpanel:focus-visible { outline: 2px solid var(--focus, #2663eb); outline-offset: 2px; }
  .agents-tabpanel { padding-top: .25rem; }
  .team-list { display: grid; gap: 1rem; margin: 1rem 0; padding: 0; list-style: none; }
  .team-card { display: grid; gap: .85rem; padding: 1rem; border: 1px solid var(--border, #d5d5d5); border-radius: .75rem; }
  .team-card-actions { display: flex; justify-content: flex-end; }
  .team-card-action { flex: 0 0 auto; max-width: 100%; }
  .team-card-heading { display: flex; align-items: flex-start; justify-content: space-between; gap: 1rem; flex-wrap: wrap; }
  .team-card-heading h2, .team-subsection h3 { margin: 0; }
  .team-card-heading p { margin: .35rem 0 0; color: var(--muted); }
  .autonomy-badge, .activity-kind { display: inline-block; padding: .15rem .5rem; border: 1px solid currentColor; border-radius: 999px; font-size: var(--fs-base); text-transform: capitalize; }
  .autonomy-badge[data-autonomous='true'] { color: var(--success, #26734d); }
  .autonomy-badge[data-autonomous='false'] { color: var(--muted); }
  .team-metrics { display: grid; grid-template-columns: repeat(auto-fit, minmax(12rem, 1fr)); gap: .65rem 1rem; margin: 0; }
  .team-metrics dt { color: var(--muted); font-size: var(--fs-base); }
  .team-metrics dd { margin: .15rem 0 0; }
  .team-subsection { padding-top: .75rem; border-top: 1px solid var(--border, #d5d5d5); }
  .team-subsection > ul { display: grid; gap: .5rem; margin: .65rem 0 0; padding: 0; list-style: none; }
  .team-subsection > ul > li { display: grid; gap: .15rem; padding: .55rem .65rem; border: 1px solid var(--border, #d5d5d5); border-radius: .5rem; }
  .team-subsection span, .team-subsection small { color: var(--muted); }
  .team-group-heading { display: flex; align-items: center; flex-wrap: wrap; gap: .5rem; }
  .team-group-heading .agent-state { font-size: var(--fs-md); }
  .team-subsection p { margin: .25rem 0; }
  .agent-picker { display: grid; gap: .4rem; max-width: 34rem; margin: 1rem 0; }
  .agent-picker label { font-weight: 600; }
  .agent-picker select { min-height: 2.5rem; padding: .35rem .5rem; }
  .activity-list { display: grid; gap: .65rem; margin: 1rem 0; padding: 0; list-style: none; }
  .activity-list li { padding: .8rem; border: 1px solid var(--border, #d5d5d5); border-radius: .6rem; }
  .activity-heading { display: flex; justify-content: space-between; align-items: center; gap: .75rem; flex-wrap: wrap; }
  .activity-heading time { color: var(--muted); }
  .activity-list p { margin: .5rem 0 0; overflow-wrap: anywhere; }
  .agents-empty, .agents-error, .agent-groups { margin: 1rem 0; padding: 1rem; border: 1px solid var(--border, #d5d5d5); border-radius: .75rem; }
  .agents-error { display: flex; align-items: center; justify-content: space-between; gap: 1rem; }
  .agents-loading { padding: 1rem; }
  .agent-groups h2 { margin: 0 0 .75rem; }
  .agent-group-list { margin: 0; padding: 0; list-style: none; }
  .agent-group-card { margin-top: .75rem; padding: .8rem; border: 1px solid var(--border, #d5d5d5); border-radius: .6rem; }
  .agent-group-heading { display: flex; align-items: center; gap: .5rem; flex-wrap: wrap; }
  .agent-group-heading .agent-state { display: inline-block; padding: .15rem .5rem; border: 1px solid currentColor; border-radius: 999px; font-size: var(--fs-base); text-transform: capitalize; }
  .agent-group-card p { margin: .5rem 0 0; color: var(--muted); }
  .agent-task-items { margin: .75rem 0 0; padding-left: 1.25rem; }
  .agent-task-items li { display: flex; justify-content: space-between; align-items: center; gap: .75rem; padding: .35rem 0; }
  .verification-badge, .queue-kind { display: inline-block; padding: .15rem .5rem; border: 1px solid currentColor; border-radius: 999px; font-size: var(--fs-base); text-transform: capitalize; }
  .owner-queue { margin: 1rem 0; padding: 1rem; border: 1px solid var(--border, #d5d5d5); border-radius: .75rem; }
  .retired-agents { margin: 1rem 0; padding: 1rem; border: 1px solid var(--border, #d5d5d5); border-radius: .75rem; }
  .retired-agents .agents-muted { margin: 0 0 .75rem; }
  .retired-agent-list { margin: 0; padding: 0; list-style: none; }
  .retired-agent-row { display: flex; align-items: center; justify-content: space-between; gap: 1rem; padding: .85rem 0; border-top: 1px solid var(--border, #d5d5d5); }
  .retired-agent-copy { min-width: 0; }
  .retired-agent-copy small { display: inline-block; margin-top: .35rem; color: var(--muted); }
  .agent-state { display: inline-block; padding: .15rem .5rem; border: 1px solid currentColor; border-radius: 999px; font-size: var(--fs-base); text-transform: capitalize; }
  .agent-state[data-state='archived'], .agent-state[data-state='retired'] { color: var(--muted); }
  .owner-queue-title { display: flex; justify-content: space-between; align-items: center; gap: .75rem; flex-wrap: wrap; }
  .owner-queue-title h2 { margin: 0 0 .75rem; }
  .owner-queue-links { display: flex; align-items: center; flex-wrap: wrap; gap: .75rem; }
  .owner-queue-list { margin: 0; padding: 0; list-style: none; }
  .owner-queue-row { display: flex; align-items: center; justify-content: space-between; gap: 1rem; padding: .85rem 0; border-top: 1px solid var(--border, #d5d5d5); }
  .owner-queue-copy { min-width: 0; }
  .owner-queue-heading { display: flex; flex-wrap: wrap; align-items: center; gap: .5rem; }
  .owner-queue-row p { margin: .35rem 0; overflow-wrap: anywhere; }
  .owner-queue-reason { color: var(--muted); }
  .owner-queue-row small, .owner-queue-row time { display: inline-block; margin: .35rem .75rem 0 0; color: var(--muted); }
  @media (max-width: 40rem) { .agents-error { align-items: flex-start; flex-direction: column; } .owner-queue-row { align-items: flex-start; flex-direction: column; } .retired-agent-row { align-items: flex-start; flex-direction: column; } .team-card-heading { align-items: flex-start; flex-direction: column; } .activity-heading { align-items: flex-start; flex-direction: column; } }
</style>
