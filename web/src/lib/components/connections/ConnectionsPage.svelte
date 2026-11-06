<script lang="ts">
  import { Cable, Plus } from '@lucide/svelte';
  import { app } from '../../app-state.svelte';
  import Button from '../ui/Button.svelte';
  import ConnectionCard from './ConnectionCard.svelte';
  import ConnectionEditor from './ConnectionEditor.svelte';
</script>

<div class="page-scroll">
  <div class="page-container">
    <header class="page-header">
      <div>
        <p class="eyebrow">Provider settings</p>
        <h1>Connections</h1>
        <p>Connect a local endpoint or an OpenAI-compatible remote provider. Keys stay on this machine and are never returned to the browser.</p>
      </div>
      <Button variant="primary" onclick={() => app.openConnectionEditor()}>
        <Plus class="icon" aria-hidden="true" /> Add connection
      </Button>
    </header>

    {#if !app.connections.length}
      <div class="empty-state">
        <Cable class="icon" aria-hidden="true" />
        <h2>No connections yet</h2>
        <p>Add Ollama, LM Studio, OpenCode Go, or any OpenAI-compatible endpoint to choose a model and start chatting.</p>
        <Button variant="primary" onclick={() => app.openConnectionEditor()}>
          <Plus class="icon" aria-hidden="true" /> Add connection
        </Button>
      </div>
    {:else}
      <div class="card-list">
        {#each app.connections as connection (connection.id)}
          <ConnectionCard {connection} />
        {/each}
      </div>
    {/if}

    <p class="footer-note">Model discovery runs only when you request it. EggUI does not send telemetry or require an Eggstack installation.</p>
  </div>
</div>

<ConnectionEditor />
