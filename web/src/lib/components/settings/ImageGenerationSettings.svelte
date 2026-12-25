<script lang="ts">
  import { app } from '../../app-state.svelte';

  const configured = $derived(
    app.imageGenerationEnabled
    && Boolean(app.imageGenerationConnectionId)
    && Boolean(app.imageGenerationModel)
  );
  const statusDetail = $derived.by(() => {
    if (!app.imageGenerationEnabled) {
      return 'Off. Turn on image generation to offer the generate_image tool in owner chats once a connection and model are set.';
    }
    if (app.connections.length === 0) {
      return 'No provider connection is available yet. Add one in Connections, then choose it here.';
    }
    if (!app.imageGenerationConnectionId) return 'Choose the connection that will serve image generation.';
    if (!app.imageGenerationModel) return 'Enter the image-generation model name for that connection.';
    return 'Ready: owner chats can call generate_image with this connection and model.';
  });

  async function changeConnection(event: Event) {
    const select = event.currentTarget as HTMLSelectElement;
    await app.setImageGenerationConnection(select.value);
    select.value = app.imageGenerationConnectionId;
  }

  async function changeModel(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    await app.setImageGenerationModel(input.value);
    input.value = app.imageGenerationModel;
  }
</script>

<section class="card settings-section" aria-labelledby="image-generation-title">
  <h2 tabindex="-1" id="image-generation-title">Image generation</h2>
  <p>
    Let owner chats generate an image on request. The model calls the <code>generate_image</code> tool and the result is
    attached to the reply like any other image attachment. Bots and delegated runs never receive this tool.
  </p>

  <div class="settings-row" id="settings-row-image-generation-enabled">
    <div class="settings-row-label">
      <h3>Enable image generation</h3>
      <p>
        Off by default. The tool is offered only when this is on and a connection and model are configured.
        Changing a setting here never calls the provider.
      </p>
    </div>
    <label class="check-row">
      <input
        type="checkbox"
        aria-label="Enable image generation"
        checked={app.imageGenerationEnabled}
        disabled={app.imageGenerationBusy}
        onchange={(event) => void app.setImageGenerationEnabled(event)}
      />
      <span>{app.imageGenerationEnabled ? 'On' : 'Off'}</span>
    </label>
  </div>

  <div class="settings-row" id="settings-row-image-generation-connection">
    <div class="settings-row-label">
      <h3>Connection</h3>
      <p>The provider connection that serves image generation. Prompts go only to this connection, using its server-side credential.</p>
    </div>
    <label class="field image-generation-field">
      <span>Image-generation connection</span>
      <select
        class="select"
        aria-label="Image-generation connection"
        value={app.imageGenerationConnectionId}
        disabled={app.imageGenerationBusy || app.connections.length === 0}
        onchange={(event) => void changeConnection(event)}
      >
        <option value="">Select a connection</option>
        {#each app.connections as connection (connection.id)}
          <option value={connection.id}>{connection.name}</option>
        {/each}
      </select>
    </label>
  </div>
  {#if app.connections.length === 0}
    <p class="hint">
      No provider connections yet. <a href="#/connections">Add a connection</a>, then choose it here for image generation.
    </p>
  {/if}

  <div class="settings-row" id="settings-row-image-generation-model">
    <div class="settings-row-label">
      <h3>Model</h3>
      <p>The image-generation model offered by that connection. No model name is assumed or filled in for you.</p>
    </div>
    <label class="field image-generation-field">
      <span>Image-generation model</span>
      <input
        class="input"
        type="text"
        aria-label="Image-generation model"
        placeholder="Your provider's image-generation model"
        autocomplete="off"
        spellcheck="false"
        value={app.imageGenerationModel}
        disabled={app.imageGenerationBusy}
        onchange={(event) => void changeModel(event)}
      />
    </label>
  </div>

  <div class="settings-row" id="settings-row-image-generation-status">
    <div class="settings-row-label">
      <h3>Status</h3>
      <p>{statusDetail}</p>
    </div>
    <span class="badge" class:badge--success={configured} class:badge--warning={!configured}>
      {configured ? 'Configured' : 'Not configured'}
    </span>
  </div>

  <p class="hint">
    Privacy and egress: prompts are sent to the configured provider connection. Generated images are stored as attachments
    and Library assets. Provider-returned URLs are never fetched. Changes save immediately.
  </p>
</section>

<style>
  .image-generation-field {
    width: min(320px, 100%);
    min-width: 0;
  }
</style>
