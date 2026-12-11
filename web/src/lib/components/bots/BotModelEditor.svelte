<script lang="ts">
  import type { BotRecord } from '../../api';
  import { app } from '../../app-state.svelte';
  import { botConnectionLabel, botModelBinding } from '../../bots-state.svelte';
  import Button from '../ui/Button.svelte';

  // Bots M010: the model binding is explicit. The row shows the pair a wake
  // will use, and the picker reuses the composer's connection/model discovery
  // without touching the composer's own selection.
  let { bot }: { bot: BotRecord } = $props();

  const binding = $derived(botModelBinding(bot));
  const busy = $derived(app.botActionBusy === bot.id);
  const saveError = $derived(app.botModelError(bot.id));
  const boundConnection = $derived(
    binding ? botConnectionLabel(binding.connectionId, app.connections) : ''
  );

  let open = $state(false);
  // The draft starts from the stored pair; a successful save refreshes the row.
  // svelte-ignore state_referenced_locally
  let connectionDraft = $state(binding?.connectionId ?? '');
  // svelte-ignore state_referenced_locally
  let modelDraft = $state(binding?.modelId ?? '');
  let customModel = $state('');

  const models = $derived(connectionDraft ? (app.modelsByConnection[connectionDraft] ?? []) : []);
  const discovering = $derived(Boolean(connectionDraft) && app.checkingId === connectionDraft);
  const canSave = $derived(Boolean(connectionDraft) && Boolean(modelDraft.trim()) && !busy);

  function discover(connectionId: string) {
    if (!connectionId || app.modelsByConnection[connectionId]) return;
    // Discovery only: choosing a bot's model never changes the composer's own
    // selection.
    void app.loadModels(connectionId, false);
  }

  function toggle() {
    open = !open;
    if (!open) return;
    connectionDraft = binding?.connectionId ?? app.connections[0]?.id ?? '';
    modelDraft = binding?.modelId ?? '';
    customModel = '';
    discover(connectionDraft);
  }

  function chooseConnection(event: Event) {
    connectionDraft = (event.currentTarget as HTMLSelectElement).value;
    modelDraft = '';
    customModel = '';
    discover(connectionDraft);
  }

  function chooseModel(event: Event) {
    modelDraft = (event.currentTarget as HTMLSelectElement).value;
  }

  function useCustomModel() {
    const clean = customModel.trim();
    if (!clean) return;
    modelDraft = clean;
    customModel = '';
  }

  function cancel() {
    open = false;
    connectionDraft = binding?.connectionId ?? '';
    modelDraft = binding?.modelId ?? '';
    customModel = '';
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (!canSave) return;
    const saved = await app.setBotModel(bot.id, connectionDraft, modelDraft);
    if (saved) open = false;
  }
</script>

<section class="bot-model" aria-label="Model for {bot.name}" data-bot-model={bot.id}>
  <div class="bot-model-head">
    <h4 class="bot-model-title">Model</h4>
    <Button
      variant="ghost"
      size="sm"
      class="bot-model-change"
      label="{binding ? 'Change' : 'Choose'} model for {bot.name}"
      disabled={busy || !app.connections.length}
      onclick={toggle}
    >
      {binding ? 'Change' : 'Choose'}
    </Button>
  </div>

  {#if binding}
    <p class="bot-model-binding" data-bot-model-binding>
      <span class="bot-model-connection">{boundConnection}</span>
      <span class="bot-model-separator" aria-hidden="true">·</span>
      <code class="bot-model-id">{binding.modelId}</code>
    </p>
  {:else}
    <p class="bot-model-empty">
      No model bound yet — send the bot a message or choose one here.
    </p>
  {/if}

  {#if open}
    <form class="bot-model-form" onsubmit={(event) => void save(event)} novalidate>
      <label class="field">
        <span>Connection</span>
        <select
          class="select"
          aria-label="Connection for {bot.name}"
          value={connectionDraft}
          onchange={chooseConnection}
          disabled={busy}
        >
          {#if !app.connections.length}
            <option value="">No connections configured</option>
          {:else if connectionDraft && !app.connections.some(connection => connection.id === connectionDraft)}
            <option value={connectionDraft}>{connectionDraft} (current)</option>
          {/if}
          {#each app.connections as connection (connection.id)}
            <option value={connection.id}>{connection.name}</option>
          {/each}
        </select>
      </label>

      <label class="field">
        <span>Model</span>
        <select
          class="select"
          aria-label="Model for {bot.name}"
          value={modelDraft}
          onchange={chooseModel}
          disabled={busy || !connectionDraft}
        >
          {#if !modelDraft}
            <option value="">{models.length ? 'Choose a model…' : 'Discover models or enter an ID'}</option>
          {:else if !models.some(model => model.id === modelDraft)}
            <option value={modelDraft}>{modelDraft} (current)</option>
          {/if}
          {#each models as model (model.id)}
            <option value={model.id}>{model.id}</option>
          {/each}
        </select>
      </label>

      <div class="bot-model-custom">
        <label class="field">
          <span>Or enter a model ID</span>
          <input
            class="input"
            bind:value={customModel}
            maxlength="200"
            aria-label="Model ID for {bot.name}"
            placeholder="model-id"
            disabled={busy}
          />
        </label>
        <Button
          variant="ghost"
          size="sm"
          label="Use model ID for {bot.name}"
          disabled={busy || !customModel.trim()}
          onclick={useCustomModel}
        >
          Use ID
        </Button>
      </div>

      <div class="inline-actions bot-model-actions">
        <Button variant="primary" type="submit" disabled={!canSave}>
          {busy ? 'Saving…' : 'Save model'}
        </Button>
        <Button variant="ghost" onclick={cancel} disabled={busy}>Cancel</Button>
        <Button
          variant="ghost"
          size="sm"
          label="Discover models for {bot.name}"
          disabled={busy || !connectionDraft || discovering}
          onclick={() => void app.loadModels(connectionDraft, false)}
        >
          {discovering ? 'Discovering…' : 'Discover models'}
        </Button>
      </div>

      <p class="hint bot-model-hint">
        A wake reuses this pair. The save is refused unless the connection exists; a model ID can
        be pinned even when discovery is offline.
      </p>
    </form>
  {/if}

  {#if saveError}
    <p class="error-text" role="alert">{saveError}</p>
  {/if}
</section>

<style>
  .bot-model {
    display: grid;
    gap: 6px;
    min-width: 0;
    border-top: 1px solid var(--border);
    padding-top: 8px;
  }

  .bot-model-head {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .bot-model-title {
    margin: 0;
    font-size: var(--fs-md);
    font-weight: 650;
  }

  :global(.bot-model-change) {
    margin-left: auto;
  }

  .bot-model-binding {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 2px 6px;
    margin: 0;
    font-size: var(--fs-md);
  }

  .bot-model-connection {
    overflow: hidden;
    min-width: 0;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .bot-model-separator {
    color: var(--muted);
  }

  .bot-model-id {
    overflow-wrap: anywhere;
    font-size: var(--fs-md);
  }

  .bot-model-empty {
    margin: 0;
    color: var(--muted);
    font-size: var(--fs-md);
  }

  .bot-model-form {
    display: grid;
    gap: 8px;
    min-width: 0;
  }

  .bot-model-custom {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    gap: 6px 10px;
    min-width: 0;
  }

  .bot-model-custom .field {
    flex: 1 1 180px;
    min-width: 0;
  }

  .bot-model-actions {
    flex-wrap: wrap;
  }

  .bot-model-hint {
    margin: 0;
  }
</style>
