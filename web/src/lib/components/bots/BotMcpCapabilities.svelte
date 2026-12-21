<script lang="ts">
  import { onMount } from 'svelte';
  import {
    allowBotCapability, approveBotMcpApproval, botMcpCapabilities, denyBotCapability, denyBotMcpApproval,
    getBotCapabilities, grantBotMcpTool, revokeBotMcpGrant, setBotAutonomy, setBotMcpCapabilitiesPaused,
    type BotCapabilitySummary, type BotMcpAvailableTool, type BotMcpCapabilities, type BotMcpExecution, type BotMcpToolGrant, type BotRecord
  } from '../../api';
  import Button from '../ui/Button.svelte';
  import BotCapabilityPolicyPanel from './BotCapabilityPolicyPanel.svelte';
  import type { ExistingCapability } from '../../bot-capability-policy';

  export let bot: BotRecord;
  let state: BotMcpCapabilities | null = null;
  let loading = false;
  let busy = '';
  let error = '';
  let notice = '';
  let selected = '';
  let latestExecution: BotMcpExecution | null = null;
  let grantOptions: BotMcpAvailableTool[] = [];
  let policy: BotCapabilitySummary | null = null;
  let policyLoading = false;
  let policyBusy = '';
  let policyError = '';
  let policyNotice = '';
  let capabilityDraft = '';

  $: grantOptions = (state?.available_tools ?? []).filter(tool =>
    !(state?.grants ?? []).some(grant => grant.server_id === tool.server_id
      && grant.tool_name === tool.tool_name && grant.metadata_hash === tool.metadata_hash)
  );

  // Bots M029: the capability policy lists the same MCP tools, so the parent
  // hands the panel the capabilities it has already loaded.
  $: policyCapabilities = (state?.available_tools ?? []).map(tool => ({
    capability: 'mcp_tool:' + tool.server_id + ':' + tool.tool_name,
    capability_class: 'third_leg',
    granted: (state?.grants ?? []).some(grant => grant.server_id === tool.server_id
      && grant.tool_name === tool.tool_name && grant.revoked_at_ms == null)
  })) as ExistingCapability[];

  async function refresh() {
    loading = true;
    error = '';
    try { state = await botMcpCapabilities(bot.id); }
    catch (cause) { error = cause instanceof Error ? cause.message : 'Could not load bot MCP capabilities.'; }
    finally { loading = false; }
  }

  async function refreshPolicy() {
    policyLoading = true;
    policyError = '';
    try { policy = await getBotCapabilities(bot.id); }
    catch (cause) { policyError = cause instanceof Error ? cause.message : 'Could not load bot tool and plugin access.'; }
    finally { policyLoading = false; }
  }

  async function performPolicy(key: string, action: () => Promise<unknown>, message: string) {
    policyBusy = key; policyError = ''; policyNotice = '';
    try { await action(); policyNotice = message; await refreshPolicy(); }
    catch (cause) { policyError = cause instanceof Error ? cause.message : 'The bot access change failed.'; }
    finally { policyBusy = ''; }
  }

  async function denyCurrentCapability() {
    const capability = capabilityDraft.trim();
    if (!capability) return;
    await performPolicy('deny', () => denyBotCapability(bot.id, capability), 'Capability denied.');
    if (!policyError) capabilityDraft = '';
  }
  async function allowCapability(capability: string) {
    await performPolicy('allow:' + capability, () => allowBotCapability(bot.id, capability), 'Capability allowed.');
  }
  async function toggleAutonomy() {
    if (!policy) return;
    await performPolicy('autonomy', () => setBotAutonomy(bot.id, !policy!.autonomous), 'Bot autonomy updated.');
  }

  async function perform(key: string, action: () => Promise<unknown>, message: string) {
    busy = key; error = ''; notice = '';
    try { await action(); notice = message; await refresh(); }
    catch (cause) { error = cause instanceof Error ? cause.message : 'The MCP capability action failed.'; }
    finally { busy = ''; }
  }

  async function addGrant() {
    const tool = grantOptions[Number(selected)];
    if (!tool) return;
    await perform('grant', () => grantBotMcpTool(bot.id, tool.server_id, tool.tool_name), 'MCP tool grant added.');
    selected = '';
  }
  async function revoke(grant: BotMcpToolGrant) {
    await perform(grant.id, () => revokeBotMcpGrant(bot.id, grant.id), 'MCP tool grant revoked.');
  }
  async function approve(id: string) {
    busy = id; error = ''; notice = ''; latestExecution = null;
    try {
      latestExecution = await approveBotMcpApproval(bot.id, id);
      notice = 'The exact MCP call was executed once.';
      await refresh();
    } catch (cause) {
      error = cause instanceof Error ? cause.message : 'The MCP approval could not be executed.';
      await refresh();
    } finally { busy = ''; }
  }
  async function deny(id: string) {
    await perform(id, () => denyBotMcpApproval(bot.id, id), 'MCP call denied.');
  }
  async function togglePaused() {
    if (!state) return;
    const resume = state.capabilities_paused;
    await perform('pause', () => setBotMcpCapabilitiesPaused(bot.id, !resume),
      resume ? 'Bot MCP capabilities resumed.' : 'Bot MCP capabilities paused; pending approvals were revoked.');
  }
  function time(ms: number): string { return new Date(ms).toLocaleString(); }

  onMount(() => { void refresh(); void refreshPolicy(); });
</script>

<section class="bot-mcp-panel" aria-label="MCP capabilities for {bot.name}">
  <div class="panel-head">
    <div>
      <h4>MCP capabilities</h4>
      <p>The policy below allows tools and plugins by default; add a specific capability to the denial list to block it. Existing MCP grants and one-time approvals remain available here.</p>
    </div>
    <Button variant={state?.capabilities_paused ? 'primary' : 'secondary'} size="sm" disabled={!state || busy === 'pause'} onclick={() => void togglePaused()}>
      {state?.capabilities_paused ? 'Resume MCP' : 'Pause MCP'}
    </Button>
  </div>

  {#if state}
    <p class="status-line">
      {#if state.capabilities_paused}Bot MCP is paused.{:else}Bot MCP is enabled.{/if}
      {#if !state.global_mcp_enabled} The global MCP switch is off in Settings → Tools.{/if}
      {#if state.global_mcp_enabled} {state.actions_today} of {state.actions_per_local_day} owner-approved calls used today.{/if}
    </p>
  {/if}
  <section class="policy-panel" aria-label="Tool and plugin access for {bot.name}">
    <div class="policy-heading"><div><h5>Tool and plugin access</h5><p class="hint">Capabilities are allowed by default; only entries in the denial list are blocked.</p></div>
      {#if policy}<Button variant={policy.autonomous ? 'primary' : 'secondary'} size="sm" label={policy.autonomous ? 'Disable autonomy for ' + bot.name : 'Enable autonomy for ' + bot.name} disabled={policyBusy === 'autonomy'} onclick={() => void toggleAutonomy()}>{policy.autonomous ? 'Disable autonomy' : 'Enable autonomy'}</Button>{/if}
    </div>
    {#if policyLoading && !policy}<p class="hint" role="status">Loading tool access…</p>{/if}
    {#if policyError}<p class="error-text" role="alert">{policyError}</p>{/if}
    {#if policyNotice}<p class="hint" role="status">{policyNotice}</p>{/if}
    {#if policy}
      <p class="status-line">Autonomy is {policy.autonomous ? 'on' : 'off'} for this bot.</p>
      <div class="policy-subsection"><h5>MCP servers</h5>
        {#if policy.servers.length}<ul class="policy-list">{#each policy.servers as server (server.id)}<li><span><strong>{server.name}</strong><small>{server.id}</small></span><span class="server-state" data-enabled={server.enabled}>{server.enabled ? 'Enabled' : 'Disabled'}</span></li>{/each}</ul>
        {:else}<p class="hint">No MCP servers are configured.</p>{/if}
      </div>
      <div class="policy-subsection"><h5>Deny a tool or plugin capability</h5>
        <label for="deny-capability-{bot.id}">Capability name</label>
        <div class="policy-input-row"><input id="deny-capability-{bot.id}" type="text" value={capabilityDraft} placeholder="e.g. server.tool or plugin.action" oninput={event => (capabilityDraft = event.currentTarget.value)} /><Button variant="secondary" size="sm" disabled={!capabilityDraft.trim() || !!policyBusy} onclick={() => void denyCurrentCapability()}>Deny</Button></div>
      </div>
      <div class="policy-subsection"><h5>Denied capabilities</h5>
        {#if policy.denied.length}
          <ul class="policy-list">{#each policy.denied as denied (denied.capability)}<li><span><strong>{denied.capability}</strong><small>Denied {time(denied.created_at_ms)}</small></span><Button variant="ghost" size="sm" label={'Allow ' + denied.capability} disabled={policyBusy === 'allow:' + denied.capability} onclick={() => void allowCapability(denied.capability)}>Allow</Button></li>{/each}</ul>
        {:else}<p class="hint">No denied capabilities. All tools and plugins are allowed by default.</p>{/if}
      </div>
    {/if}
  </section>
  {#if loading && !state}<p class="hint">Loading MCP controls…</p>{/if}
  {#if error}<p class="error-text" role="alert">{error}</p>{/if}
  {#if notice}<p class="hint" role="status">{notice}</p>{/if}

  {#if state}
    <div class="grant-form">
      <label for="bot-mcp-tool-{bot.id}">Grant an owner-approved tool</label>
      <div class="grant-controls">
        <select id="bot-mcp-tool-{bot.id}" bind:value={selected} disabled={!grantOptions.length || busy === 'grant'}>
          <option value="">{grantOptions.length ? 'Choose an MCP tool…' : 'No ungranted approved tools'}</option>
          {#each grantOptions as tool, index (tool.server_id + ':' + tool.tool_name + ':' + tool.metadata_hash)}
            <option value={String(index)}>{tool.server_name} · {tool.tool_name}</option>
          {/each}
        </select>
        <Button variant="secondary" size="sm" disabled={!selected || busy === 'grant'} onclick={() => void addGrant()}>
          {busy === 'grant' ? 'Granting…' : 'Grant'}
        </Button>
      </div>
      {#if !state.available_tools.length}<p class="hint">Approve and enable an MCP tool in Settings → Tools before granting it to a bot.</p>{/if}
    </div>

    <div class="subsection">
      <h5>Current grants</h5>
      {#if state.grants.length}
        <ul>
          {#each state.grants as grant (grant.id)}
            <li class="grant-row">
              <span><strong>{grant.server_id}</strong> · {grant.tool_name}</span>
              <Button variant="ghost" size="sm" disabled={busy === grant.id} onclick={() => void revoke(grant)}>Revoke</Button>
            </li>
          {/each}
        </ul>
      {:else}<p class="hint">No MCP tools are granted to this bot.</p>{/if}
    </div>

    <BotCapabilityPolicyPanel botId={bot.id} capabilities={policyCapabilities} />

    <div class="subsection">
      <h5>Pending owner approvals ({state.pending_approvals.length})</h5>
      {#if state.pending_approvals.length}
        <ul class="approval-list">
          {#each state.pending_approvals as approval (approval.id)}
            <li class="approval-card">
              <div class="approval-title"><strong>{approval.server_id} · {approval.tool_name}</strong><span>Expires {time(approval.expires_at_ms)}</span></div>
              <p>Run {approval.requesting_run_id}</p>
              <details>
                <summary>Review exact arguments</summary>
                <pre>{JSON.stringify(approval.arguments, null, 2)}</pre>
                <small>SHA-256 {approval.arguments_hash}</small>
              </details>
              <div class="approval-actions">
                <Button variant="primary" size="sm" disabled={busy === approval.id || state.capabilities_paused || !state.global_mcp_enabled} onclick={() => void approve(approval.id)}>
                  {busy === approval.id ? 'Executing…' : 'Approve and execute once'}
                </Button>
                <Button variant="ghost" size="sm" disabled={busy === approval.id} onclick={() => void deny(approval.id)}>Deny</Button>
              </div>
            </li>
          {/each}
        </ul>
      {:else}<p class="hint">No pending MCP calls.</p>{/if}
    </div>

    {#if latestExecution}
      <div class="execution-result" role="status">
        <h5>One-time call result · {latestExecution.tool_name}</h5>
        <pre>{latestExecution.content_text}</pre>
        {#if latestExecution.is_error}<p class="error-text">The MCP tool reported an error.</p>{/if}
      </div>
    {/if}

    <div class="subsection">
      <h5>Recent audit</h5>
      {#if state.audit.length}
        <ul class="audit-list">
          {#each state.audit.slice(0, 12) as event (event.id)}
            <li><span>{event.decision} · {event.tool_name}</span><small>{event.reason} · {time(event.created_at_ms)}</small></li>
          {/each}
        </ul>
      {:else}<p class="hint">No MCP capability activity recorded.</p>{/if}
    </div>
  {/if}
</section>

<style>
  .bot-mcp-panel { display: grid; grid-template-columns: minmax(0, 1fr); gap: 10px; min-width: 0; border-top: 1px solid var(--border); padding-top: 10px; }
  .bot-mcp-panel > * { min-width: 0; }
  .panel-head, .grant-controls, .approval-title, .approval-actions { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .panel-head > div { min-width: 0; }
  h4, h5, p { margin: 0; }
  h4 { font-size: var(--fs-lg); }
  h5 { font-size: var(--fs-md); }
  .panel-head p, .hint, .status-line, small, .approval-title span { color: var(--muted); font-size: var(--fs-md); }
  .grant-form, .subsection, .policy-subsection { display: grid; grid-template-columns: minmax(0, 1fr); gap: 6px; min-width: 0; }
  .grant-form > *, .subsection > *, .policy-subsection > * { min-width: 0; }
  .policy-panel { display: grid; grid-template-columns: minmax(0, 1fr); gap: 10px; min-width: 0; border: 1px solid var(--border); border-radius: var(--radius-sm); padding: 10px; }
  .policy-panel > * { min-width: 0; }
  .policy-heading, .policy-list li, .policy-input-row { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .policy-heading > div, .policy-list li > span:first-child { min-width: 0; }
  .policy-heading { align-items: flex-start; }
  .policy-panel label { font-size: var(--fs-md); font-weight: 600; }
  .policy-input-row input { min-width: 0; flex: 1; }
  .policy-subsection { padding-top: 8px; border-top: 1px solid var(--border); }
  .policy-list li { padding: 4px 0; }
  .policy-list li > span:first-child { display: grid; gap: 2px; overflow-wrap: anywhere; }
  .server-state { color: var(--muted); font-size: var(--fs-md); }
  .server-state[data-enabled='true'] { color: var(--success, #26734d); }
  .server-state[data-enabled='false'] { color: var(--muted); }
  .grant-form label { font-size: var(--fs-md); font-weight: 600; }
  .grant-controls select { min-width: 0; flex: 1; }
  ul { display: grid; gap: 5px; margin: 0; padding: 0; list-style: none; }
  .grant-row { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .approval-card { display: grid; gap: 8px; border: 1px solid var(--border); border-radius: var(--radius-sm); padding: 8px; }
  .approval-title { align-items: flex-start; }
  .approval-title span { text-align: right; }
  .approval-card p { overflow-wrap: anywhere; color: var(--muted); font-size: var(--fs-md); }
  details { min-width: 0; }
  summary { cursor: pointer; font-size: var(--fs-md); font-weight: 600; }
  pre { max-height: 220px; overflow: auto; margin: 6px 0; padding: 8px; border-radius: var(--radius-sm); background: var(--surface-raised, var(--surface)); font: var(--fs-md)/1.45 ui-monospace, monospace; white-space: pre-wrap; overflow-wrap: anywhere; }
  .approval-actions { justify-content: flex-start; flex-wrap: wrap; }
  .audit-list li { display: grid; gap: 2px; font-size: var(--fs-md); }
  .execution-result { display: grid; gap: 4px; }
</style>
