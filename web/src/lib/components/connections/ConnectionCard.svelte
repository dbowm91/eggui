<script lang="ts">
  import { Check, LoaderCircle, Star } from '@lucide/svelte';
  import type { Connection } from '../../api';
  import { app } from '../../app-state.svelte';
  import Button from '../ui/Button.svelte';

  let { connection }: { connection: Connection } = $props();
  let showModels = $state(false);
  let modelQuery = $state('');

  const models = $derived(app.modelsByConnection[connection.id] ?? []);
  const loaded = $derived(Object.prototype.hasOwnProperty.call(app.modelsByConnection, connection.id));
  const filteredModels = $derived(
    modelQuery.trim()
      ? models.filter(model => `${model.id} ${model.owned_by ?? ''}`.toLowerCase().includes(modelQuery.trim().toLowerCase()))
      : models
  );
</script>

<article class="card connection-card">
  <div class="connection-card-head">
    <div>
      <h2>{connection.name}</h2>
      <p class="connection-endpoint">{connection.base_url}</p>
    </div>
    <div class="connection-badges">
      <span class="badge" class:badge--success={connection.authentication_configured} class:badge--danger={!connection.authentication_configured}>
        {connection.authentication_configured ? 'Key set' : 'No key'}
      </span>
      {#if connection.send_opencode_session}<span class="badge badge--accent">OpenCode session</span>{/if}
    </div>
  </div>

  <div class="connection-actions">
    <Button variant="secondary" size="sm" onclick={() => void app.testConnection(connection)} disabled={app.checkingId === connection.id}>
      {#if app.checkingId === connection.id}<LoaderCircle class="icon-sm spin" aria-hidden="true" />{/if}
      {app.checkingId === connection.id ? 'Checking…' : 'Test & discover'}
    </Button>
    <Button variant="ghost" size="sm" onclick={() => app.openConnectionEditor(connection)}>Edit</Button>
    <Button variant="danger" size="sm" onclick={() => void app.removeConnection(connection)}>Remove</Button>
    <button class="btn btn--ghost btn--sm" type="button" aria-expanded={showModels} onclick={() => (showModels = !showModels)}>
      Models {loaded ? `(${models.length})` : ''}
    </button>
  </div>

  {#if showModels}
    <div class="model-browser">
      <div class="model-browser-head">
        <h3>Available models</h3>
        <label class="sr-only" for="model-search-{connection.id}">Search models from {connection.name}</label>
        <input
          id="model-search-{connection.id}"
          class="input model-search"
          bind:value={modelQuery}
          placeholder="Filter models…"
          disabled={!loaded}
        />
      </div>
      {#if !loaded}
        <p class="hint">Model discovery runs only when you ask. Use “Test &amp; discover” to fetch this provider's model list.</p>
      {:else if !models.length}
        <p class="hint">Provider returned no models.</p>
      {:else}
        <ul class="model-list" aria-label="Models from {connection.name}">
          {#each filteredModels as model (model.id)}
            <li class="model-row">
              <span class="model-name">{model.id}</span>
              {#if model.owned_by}<span class="model-owned">{model.owned_by}</span>{/if}
              <div class="model-row-actions">
                <button
                  class="btn btn--ghost btn--icon btn--sm"
                  type="button"
                  aria-label={app.favoriteModels.includes(`${connection.id}:${model.id}`) ? `Remove ${model.id} from favorites` : `Add ${model.id} to favorites`}
                  aria-pressed={app.favoriteModels.includes(`${connection.id}:${model.id}`)}
                  onclick={() => app.toggleFavorite(connection, model)}
                >
                  <Star class="icon-sm" fill={app.favoriteModels.includes(`${connection.id}:${model.id}`) ? 'currentColor' : 'none'} aria-hidden="true" />
                </button>
                <button
                  class="btn btn--ghost btn--sm"
                  type="button"
                  aria-pressed={app.defaultModel === `${connection.id}:${model.id}`}
                  onclick={() => app.chooseDefault(connection, model)}
                >
                  {#if app.defaultModel === `${connection.id}:${model.id}`}<Check class="icon-sm" aria-hidden="true" /> Default{:else}Set default{/if}
                </button>
              </div>
            </li>
          {/each}
          {#if !filteredModels.length}
            <li class="hint model-empty-row">No models match this filter.</li>
          {/if}
        </ul>
      {/if}
    </div>
  {/if}
</article>
