<script lang="ts">
  import { Popover } from 'bits-ui';
  import { ChevronDown, LoaderCircle, Search, Star } from '@lucide/svelte';
  import { app } from '../../app-state.svelte';

  type Row = {
    key: string;
    connectionId: string;
    connectionName: string;
    modelId: string;
    favorite: boolean;
    thinking?: { levels: string[]; default: string | null; source: string };
  };

  let open = $state(false);
  let query = $state('');
  let customModel = $state('');
  let activeIndex = $state(0);
  let searchInput = $state<HTMLInputElement | undefined>(undefined);

  const rows = $derived<Row[]>(
    app.connections.filter(connection => !app.selectedConnectionId || connection.id === app.selectedConnectionId).reduce<Row[]>((all, connection) => {
      for (const model of app.modelsByConnection[connection.id] ?? []) {
        all.push({
          key: `${connection.id}:${model.id}`,
          connectionId: connection.id,
          connectionName: connection.name,
          modelId: model.id,
          favorite: app.favoriteModels.includes(`${connection.id}:${model.id}`),
          thinking: model.thinking
        });
      }
      return all;
    }, [])
  );

  const filtered = $derived(
    query.trim()
      ? rows.filter(row => `${row.connectionName} ${row.modelId}`.toLowerCase().includes(query.trim().toLowerCase()))
      : rows
  );

  const groups = $derived.by(() => {
    const map = new Map<string, Row[]>();
    for (const row of filtered) {
      const list = map.get(row.connectionName) ?? [];
      list.push(row);
      map.set(row.connectionName, list);
    }
    return [...map.entries()].map(([name, items]) => ({ name, items }));
  });

  $effect(() => {
    if (!open) return;
    query = '';
    activeIndex = 0;
    requestAnimationFrame(() => searchInput?.focus());
    if (!app.selectedConnectionId && app.connections.length) {
      app.selectedConnectionId = app.connections[0].id;
    }
    const connectionId = app.selectedConnectionId;
    if (connectionId && !Object.prototype.hasOwnProperty.call(app.modelsByConnection, connectionId)) {
      void app.loadModels(connectionId);
    }
  });

  function choose(row: Row) {
    app.selectedConnectionId = row.connectionId;
    app.selectedModelId = row.modelId;
    open = false;
  }

  function capability(row: Row): 'allowed' | 'blocked' | 'unknown' {
    const owner = app.attachmentCapabilities[`${row.connectionId}:${row.modelId}`];
    if (owner === 'images_allowed') return 'allowed';
    if (owner === 'images_blocked') return 'blocked';
    return (app.modelsByConnection[row.connectionId] ?? []).find(model => model.id === row.modelId)?.image_capability ?? 'unknown';
  }

  function chooseCustom() {
    if (!customModel.trim() || !app.selectedConnectionId) return;
    app.selectedModelId = customModel.trim();
    customModel = '';
    open = false;
  }

  function keydown(event: KeyboardEvent) {
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      activeIndex = Math.min(activeIndex + 1, Math.max(filtered.length - 1, 0));
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      activeIndex = Math.max(activeIndex - 1, 0);
    } else if (event.key === 'Enter' && filtered[activeIndex]) {
      event.preventDefault();
      choose(filtered[activeIndex]);
    } else if (event.key === 'Escape') {
      event.preventDefault();
      open = false;
    }
  }

</script>

<Popover.Root bind:open>
  <Popover.Trigger class="btn btn--ghost btn--sm model-picker-trigger" aria-label="Choose model: {app.modelDisplay}">
    <span>{app.modelDisplay}</span>
    <ChevronDown class="icon-sm" aria-hidden="true" />
  </Popover.Trigger>
  <Popover.Portal>
    <Popover.Content class="popover-content model-picker-content" sideOffset={8} align="start" preventScroll={false}>
      {#if !app.connections.length}
        <div class="context-section">
          <p>No provider connections are configured.</p>
          <a class="btn btn--secondary btn--sm" href="#/connections" onclick={() => (open = false)}>Open connections</a>
        </div>
      {:else}
        <div class="model-picker-connections" role="group" aria-label="Connections">
          {#each app.connections as connection (connection.id)}
            <button
              class="folder-chip"
              class:is-active={app.selectedConnectionId === connection.id}
              type="button"
              onclick={() => app.selectConnection(connection.id)}
            >
              {connection.name}
            </button>
          {/each}
        </div>
        {#if app.checkingId === app.selectedConnectionId}
          <p class="hint model-picker-empty"><LoaderCircle class="icon-sm spin" aria-hidden="true" /> Discovering models…</p>
        {/if}
        <label class="sr-only" for="model-picker-search">Search models</label>
        <input
          id="model-picker-search"
          class="model-picker-search"
          bind:this={searchInput}
          bind:value={query}
          oninput={() => (activeIndex = 0)}
          onkeydown={keydown}
          role="combobox"
          aria-autocomplete="list"
          aria-expanded="true"
          aria-controls={filtered.length ? 'model-picker-list' : undefined}
          aria-activedescendant={filtered[activeIndex] ? `model-option-${activeIndex}` : undefined}
          placeholder="Search models…"
        />
        {#if filtered.length}
          <div class="model-picker-list" id="model-picker-list" role="listbox" aria-label="Models">
            {#each groups as group (group.name)}
              <p class="model-picker-group">{group.name}</p>
              {#each group.items as row (row.key)}
                {@const index = filtered.indexOf(row)}
                {@const imageState = capability(row)}
                <button
                  id="model-option-{index}"
                  class="model-option"
                  type="button"
                  role="option"
                  aria-selected={app.selectedConnectionId === row.connectionId && app.selectedModelId === row.modelId}
                  onclick={() => choose(row)}
                >
                  <span>{row.modelId}</span>
                  {#if row.thinking}
                    <span
                      class="badge model-thinking-badge"
                      title={`Thinking levels: ${row.thinking.levels.join(', ')}`}
                    >
                      thinking ×{row.thinking.levels.length}
                    </span>
                  {/if}
                  {#if imageState !== 'unknown'}
                    <span
                      class="badge model-image-badge"
                      class:badge--accent={imageState === 'allowed'}
                      title={imageState === 'allowed' ? 'This model accepts images.' : 'This model does not accept images.'}
                    >
                      {imageState === 'allowed' ? 'images' : 'no images'}
                    </span>
                  {/if}
                  {#if row.favorite}<Star class="icon-sm" fill="currentColor" aria-hidden="true" />{/if}
                  {#if app.selectedConnectionId === row.connectionId && app.selectedModelId === row.modelId}
                    <span class="model-option-check" aria-hidden="true">✓</span>
                  {/if}
                </button>
              {/each}
            {/each}
          </div>
        {:else}
          <p class="hint model-picker-empty" role="status">{rows.length ? 'No discovered models match. You can enter a model ID below.' : 'No models discovered for this connection yet. Use Discover models or enter an ID below.'}</p>
        {/if}
        <div class="model-picker-footer">
          <div class="inline-actions">
            <span class="hint">Connection: {app.selectedConnection?.name ?? 'none'}</span>
            {#if app.selectedConnectionId}
              <button class="btn btn--ghost btn--sm" type="button" onclick={() => void app.loadModels()} disabled={app.checkingId === app.selectedConnectionId}>
                {#if app.checkingId === app.selectedConnectionId}<LoaderCircle class="icon-sm spin" aria-hidden="true" />{/if}
                Discover models
              </button>
            {/if}
          </div>
          <form class="inline-actions" onsubmit={(event) => { event.preventDefault(); chooseCustom(); }}>
            <input class="input" bind:value={customModel} maxlength="512" placeholder="Or enter a model ID" aria-label="Custom model ID" />
            <button class="btn btn--secondary btn--sm" type="submit" disabled={!customModel.trim() || !app.selectedConnectionId}>Use ID</button>
          </form>
        </div>
      {/if}
    </Popover.Content>
  </Popover.Portal>
</Popover.Root>
