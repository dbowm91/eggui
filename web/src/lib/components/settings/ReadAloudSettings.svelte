<script lang="ts">
  import { app } from '../../app-state.svelte';

  const configured = $derived(
    Boolean(app.ttsConnectionId) && Boolean(app.ttsModel) && Boolean(app.ttsVoice)
  );
  const statusDetail = $derived.by(() => {
    if (app.connections.length === 0) {
      return 'No provider connection is available yet. Add one in Connections, then choose it here for read-aloud.';
    }
    if (!app.ttsConnectionId) return 'Choose the connection that will synthesize read-aloud audio.';
    if (!app.ttsModel) return 'Enter the speech model name for that connection.';
    if (!app.ttsVoice) return 'Enter a voice name to finish configuring read-aloud.';
    return 'Ready: Read aloud uses this connection, model and voice.';
  });

  async function changeConnection(event: Event) {
    const select = event.currentTarget as HTMLSelectElement;
    await app.setTtsConnection(select.value);
    select.value = app.ttsConnectionId;
  }

  async function changeModel(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    await app.setTtsModel(input.value);
    input.value = app.ttsModel;
  }

  async function changeVoice(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    await app.setTtsVoice(input.value);
    input.value = app.ttsVoice;
  }
</script>

<section class="card settings-section" aria-labelledby="read-aloud-title">
  <h2 tabindex="-1" id="read-aloud-title">Read aloud</h2>
  <p>
    Configure text-to-speech for the manual <strong>Read aloud</strong> action on completed assistant messages and Space
    pages. Read aloud requires this configured connection, a model and a voice; there is no browser speech fallback and
    no default model or voice.
  </p>

  <div class="settings-row" id="settings-row-read-aloud-connection">
    <div class="settings-row-label">
      <h3>Connection</h3>
      <p>The provider connection that synthesizes read-aloud audio. Its credential stays on the server.</p>
    </div>
    <label class="field read-aloud-field">
      <span>Read-aloud connection</span>
      <select
        class="select"
        aria-label="Read-aloud connection"
        value={app.ttsConnectionId}
        disabled={app.readAloudBusy || app.connections.length === 0}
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
      No provider connections yet. <a href="#/connections">Add a connection</a>, then choose it here for read-aloud.
    </p>
  {/if}

  <div class="settings-row" id="settings-row-read-aloud-model">
    <div class="settings-row-label">
      <h3>Model</h3>
      <p>The speech model offered by that connection. No model name is assumed or filled in for you.</p>
    </div>
    <label class="field read-aloud-field">
      <span>Read-aloud model</span>
      <input
        class="input"
        type="text"
        aria-label="Read-aloud model"
        placeholder="Your provider's speech model"
        autocomplete="off"
        spellcheck="false"
        value={app.ttsModel}
        disabled={app.readAloudBusy}
        onchange={(event) => void changeModel(event)}
      />
    </label>
  </div>

  <div class="settings-row" id="settings-row-read-aloud-voice">
    <div class="settings-row-label">
      <h3>Voice</h3>
      <p>The provider voice name used for each synthesis request. Enter the exact voice your provider documents.</p>
    </div>
    <label class="field read-aloud-field">
      <span>Read-aloud voice</span>
      <input
        class="input"
        type="text"
        aria-label="Read-aloud voice"
        placeholder="Your provider's voice name"
        autocomplete="off"
        spellcheck="false"
        value={app.ttsVoice}
        disabled={app.readAloudBusy}
        onchange={(event) => void changeVoice(event)}
      />
    </label>
  </div>

  <div class="settings-row" id="settings-row-read-aloud-status">
    <div class="settings-row-label">
      <h3>Status</h3>
      <p>{statusDetail}</p>
    </div>
    <span class="badge" class:badge--success={configured} class:badge--warning={!configured}>
      {configured ? 'Configured' : 'Not configured'}
    </span>
  </div>

  <p class="hint">
    Privacy and egress: text is sent to the configured provider only when you press Read aloud. Audio is transient and is
    not saved. Nothing plays automatically, including bot replies. Each request is limited to 4,096 characters. Changes
    save immediately.
  </p>
</section>

<style>
  .read-aloud-field {
    width: min(320px, 100%);
    min-width: 0;
  }
</style>
