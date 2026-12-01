<script lang="ts">
  import { untrack } from 'svelte';
  import { patchAgent, toolsList, type AgentTreeNode, type ToolRow } from '../../api';

  type AgentToolsPolicy = { tools: string[]; removed: { id: string; reason: string }[] };
  type AgentWithTools = AgentTreeNode & { tools?: string[]; tools_mode?: string };

  let { agent, policy, onchanged }: { agent: AgentWithTools; policy: AgentToolsPolicy; onchanged?: () => void } = $props();
  const initialToolState = untrack(() => ({
    mode: agent.tools_mode === 'inherit' ? 'inherit' as const : 'restricted' as const,
    selected: agent.tools_mode === 'inherit' ? [...policy.tools] : [...(agent.tools ?? [])]
  }));
  let mode = $state<'inherit' | 'restricted'>(initialToolState.mode);
  let selected = $state<string[]>(initialToolState.selected);
  let catalog = $state<ToolRow[]>([]);
  let loading = $state(true);
  let pending = $state(false);
  let error = $state('');
  const selectableTools = $derived(catalog.filter(tool => tool.available && tool.effective));

  $effect(() => {
    const id = agent.id;
    let current = true;
    loading = true;
    error = '';
    void toolsList().then(result => { if (current) catalog = result.tools ?? []; }).catch(cause => {
      if (current) error = cause instanceof Error ? cause.message : 'The tool catalog could not be loaded.';
    }).finally(() => { if (current) loading = false; });
    return () => { current = false; };
  });

  function toggle(toolId: string): void {
    selected = selected.includes(toolId) ? selected.filter(id => id !== toolId) : [...selected, toolId];
  }

  async function save(): Promise<void> {
    pending = true;
    error = '';
    try {
      if (mode === 'inherit') await patchAgent(agent.id, { tools_mode: 'inherit' });
      else await patchAgent(agent.id, { tools_mode: 'restricted', tools: [...selected] });
      onchanged?.();
    } catch (cause) {
      error = cause instanceof Error ? cause.message : 'The tool policy could not be saved.';
    } finally { pending = false; }
  }
</script>

<section class="agent-tools" aria-labelledby="agent-tools-heading">
  <h3 id="agent-tools-heading">Tool access</h3>
  <p>Effective tools ({policy.tools.length}): {policy.tools.length ? policy.tools.join(', ') : 'None'}</p>
  {#if policy.removed.length}
    <div class="removed-tools">
      <p>Removed tools ({policy.removed.length})</p>
      <ul>{#each policy.removed as item (item.id)}<li><code>{item.id}</code>: {item.reason}</li>{/each}</ul>
    </div>
  {/if}
  <label for="agent-tools-mode">Access mode</label>
  <select id="agent-tools-mode" bind:value={mode} disabled={pending}>
    <option value="inherit">Inherit parent tools</option>
    <option value="restricted">Restrict to selected tools</option>
  </select>
  {#if mode === 'restricted'}
    <fieldset disabled={pending || loading || selectableTools.length === 0}>
      <legend>Allowed tools</legend>
      {#each selectableTools as tool (tool.id)}
        <label class="tool-option"><input type="checkbox" checked={selected.includes(tool.id)} onchange={() => toggle(tool.id)} /> <span>{tool.name} <code>{tool.id}</code></span></label>
      {/each}
      {#if !loading && selectableTools.length === 0}<p>No available tools in the current catalog.</p>{/if}
    </fieldset>
  {/if}
  {#if loading}<p role="status">Loading tool catalog…</p>{/if}
  {#if error}<p role="alert">{error}</p>{/if}
  <button class="btn btn--secondary" type="button" disabled={pending || loading} onclick={() => void save()}>{pending ? 'Saving…' : 'Save tool access'}</button>
</section>

<style>
  .agent-tools { margin: .75rem 0; padding-top: .75rem; border-top: 1px solid var(--border, #d5d5d5); }
  .agent-tools h3 { margin-bottom: .35rem; }
  .agent-tools fieldset { display: grid; gap: .35rem; margin: .6rem 0; }
  .tool-option { display: flex; align-items: baseline; gap: .4rem; }
  .tool-option code { color: var(--muted); }
</style>
