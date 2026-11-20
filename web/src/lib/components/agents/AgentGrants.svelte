<script lang="ts">
  import { agentAudit, agentGrants, createAgentGrant, revokeAgentGrant, type AgentAuditEntry, type AgentGrantRecord } from '../../api';
  let { agentId }: { agentId: string } = $props();
  let grants = $state<AgentGrantRecord[]>([]);
  let audit = $state<AgentAuditEntry[]>([]);
  let capability = $state('');
  let scope = $state('');
  let loading = $state(true);
  let pending = $state(false);
  let unavailable = $state(false);
  let error = $state('');

  /** The server takes a scope as a JSON object, so free text is rejected
   * rather than silently reshaped into something the grant does not mean. */
  function parseScope(raw: string): Record<string, unknown> {
    try {
      const parsed = JSON.parse(raw);
      if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) return parsed as Record<string, unknown>;
    } catch {
      throw new Error('Scope must be a JSON object, for example {"server":"notes"}.');
    }
    throw new Error('Scope must be a JSON object.');
  }
  function scopeText(scope: Record<string, unknown> | null): string {
    if (!scope) return '';
    const keys = Object.keys(scope);
    if (!keys.length) return '';
    return keys.map(key => key + '=' + String(scope[key])).join(', ');
  }

  async function load(id: string): Promise<void> {
    loading = true;
    error = '';
    unavailable = false;
    try {
      const [nextGrants, nextAudit] = await Promise.all([agentGrants(id), agentAudit(id)]);
      grants = nextGrants;
      audit = nextAudit;
    } catch (cause) {
      const detail = cause as Error & { status?: number; code?: string };
      unavailable = detail.status === 404 || detail.code === 'not_found' || /\b404\b/.test(detail.message ?? '');
      error = unavailable ? 'Grants and audit are not available yet.' : cause instanceof Error ? cause.message : 'Agent access could not be loaded.';
    } finally { loading = false; }
  }
  $effect(() => { void load(agentId); });

  async function add(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (!capability.trim() || pending) return;
    pending = true;
    error = '';
    try {
      await createAgentGrant({ agent_id: agentId, capability: capability.trim(), ...(scope.trim() ? { scope: parseScope(scope) } : {}) });
      capability = '';
      scope = '';
      await load(agentId);
    } catch (cause) {
      const detail = cause as Error & { status?: number; code?: string };
      unavailable = detail.status === 404 || detail.code === 'not_found' || /\b404\b/.test(detail.message ?? '');
      error = unavailable ? 'Grant management is not available yet.' : cause instanceof Error ? cause.message : 'The grant could not be created.';
    } finally { pending = false; }
  }
  async function revoke(id: string): Promise<void> {
    pending = true;
    error = '';
    try { await revokeAgentGrant(agentId, id); await load(agentId); }
    catch (cause) { error = cause instanceof Error ? cause.message : 'The grant could not be revoked.'; }
    finally { pending = false; }
  }
</script>

<section class="agent-grants" aria-labelledby="agent-grants-heading">
  <h3 id="agent-grants-heading">Grants and audit</h3>
  {#if loading}<p role="status">Loading grants…</p>
  {:else if unavailable}<p role="status">{error}</p>
  {:else if error}<p role="alert">{error}</p>
  {:else}
    <h4>Capabilities</h4>
    {#if grants.length}<ul>{#each grants as grant (grant.id)}<li><span>{grant.capability}{grant.scope ? ' · ' + scopeText(grant.scope) : ''}</span>{#if !grant.revoked_at_ms}<button class="btn btn--secondary" type="button" disabled={pending} aria-label={'Revoke ' + grant.capability} onclick={() => void revoke(grant.id)}>Revoke</button>{:else}<small>Revoked</small>{/if}</li>{/each}</ul>
    {:else}<p>No grants.</p>{/if}
    <form onsubmit={add}>
      <label for="grant-capability">Capability</label><input id="grant-capability" bind:value={capability} required />
      <label for="grant-scope">Scope (JSON object, optional)</label><input id="grant-scope" bind:value={scope} placeholder={'{"server":"notes"}'} />
      <button class="btn btn--secondary" type="submit" disabled={pending || !capability.trim()}>Grant capability</button>
    </form>
    <h4>Recent audit</h4>
    {#if audit.length}<ul>{#each audit.slice(0, 10) as entry (entry.id)}<li>{entry.capability ?? entry.kind}: {entry.outcome} · {new Date(entry.created_at_ms).toLocaleString()}</li>{/each}</ul>{:else}<p>No audit entries.</p>{/if}
  {/if}
</section>

<style>
  .agent-grants { margin: .75rem 0; padding-top: .75rem; border-top: 1px solid var(--border, #d5d5d5); }
  .agent-grants ul { padding-left: 1.2rem; }
  .agent-grants li { display: flex; justify-content: space-between; gap: .5rem; margin: .35rem 0; }
  .agent-grants form { display: grid; max-width: 26rem; gap: .4rem; margin: .75rem 0; }
</style>
