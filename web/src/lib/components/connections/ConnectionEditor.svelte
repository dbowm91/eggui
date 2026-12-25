<script lang="ts">
  import { Dialog } from 'bits-ui';
  import { X } from '@lucide/svelte';
  import { app } from '../../app-state.svelte';
  import Button from '../ui/Button.svelte';
  import { withoutStyle } from '../ui/props';

  const presets = [
    { value: 'ollama' as const, label: 'Ollama' },
    { value: 'lmstudio' as const, label: 'LM Studio' },
    { value: 'opencode' as const, label: 'OpenCode Go' },
    { value: 'custom' as const, label: 'Custom' }
  ];
</script>

<Dialog.Root
  open={app.connectionEditorOpen}
  onOpenChange={(open) => { if (!open && !app.connectionSaving) app.closeConnectionEditor(); }}
>
  <Dialog.Overlay>
    {#snippet child({ props })}
      {@const overlayProps = withoutStyle(props)}
      <div {...overlayProps} class="dialog-overlay"></div>
    {/snippet}
  </Dialog.Overlay>
  <Dialog.Content preventScroll={false}>
    {#snippet child({ props })}
      {@const contentProps = withoutStyle(props)}
      <div {...contentProps} class="dialog-content dialog-content--wide">
        <form onsubmit={(event) => void app.saveConnection(event)}>
          <div class="dialog-header">
            <div>
              <Dialog.Title class="dialog-title">{app.connectionEditorId ? 'Edit connection' : 'Add connection'}</Dialog.Title>
              <Dialog.Description class="dialog-description">
                Connect a local or OpenAI-compatible endpoint. Keys are stored server-side and never returned to this page.
              </Dialog.Description>
            </div>
            <button class="btn btn--ghost btn--icon btn--sm" type="button" aria-label="Close connection editor" disabled={app.connectionSaving} onclick={() => app.closeConnectionEditor()}>
              <X class="icon-sm" aria-hidden="true" />
            </button>
          </div>

          <div class="dialog-body">
            {#if !app.connectionEditorId}
              <div class="field">
                <span>Start from a provider</span>
                <div class="inline-actions">
                  {#each presets as preset (preset.value)}
                    <Button variant="secondary" size="sm" disabled={app.connectionSaving} onclick={() => app.applyProviderPreset(preset.value)}>{preset.label}</Button>
                  {/each}
                </div>
                <span class="hint">Presets fill the endpoint fields. You can change every value before saving.</span>
              </div>
            {/if}

            <div class="connection-form-grid">
              <label class="field">
                <span>Connection name</span>
                <input class="input" bind:value={app.connectionForm.name} maxlength="80" placeholder="Local model" required disabled={app.connectionSaving} />
              </label>
              <label class="field">
                <span>API base URL</span>
                <input class="input" bind:value={app.connectionForm.base_url} type="url" maxlength="2048" spellcheck="false" placeholder="http://127.0.0.1:11434/v1" required disabled={app.connectionSaving} />
                <span class="hint">OpenAI-compatible API base URL.</span>
              </label>
              <label class="field">
                <span>Model discovery URL <span class="hint">optional</span></span>
                <input class="input" bind:value={app.connectionForm.models_url} type="url" maxlength="2048" spellcheck="false" placeholder="https://api.example/v1/models" disabled={app.connectionSaving} />
                <span class="hint">Use when models are listed somewhere other than the API base plus <code>/models</code>.</span>
              </label>
              <label class="field">
                <span>API key <span class="hint">optional</span></span>
                <input
                  class="input"
                  bind:value={app.connectionForm.api_key}
                  disabled={app.connectionSaving}
                  type="password"
                  maxlength="4096"
                  spellcheck="false"
                  autocomplete="new-password"
                  placeholder={app.connectionEditorId ? 'Leave blank to keep the saved key' : 'Paste provider API key'}
                  oninput={() => { app.connectionForm.clear_credentials = false; }}
                />
                <span class="hint">Enter only on localhost or HTTPS. Saved keys are write-only.</span>
              </label>
              <label class="field">
                <span>API key environment variable <span class="hint">optional</span></span>
                <input class="input" bind:value={app.connectionForm.api_key_env} maxlength="128" spellcheck="false" autocomplete="off" placeholder="OPENAI_API_KEY" disabled={app.connectionSaving} oninput={() => { app.connectionForm.clear_credentials = false; }} />
                <span class="hint">Alternative to saving a key here. Set it before starting EggUI.</span>
              </label>
            </div>

            <label class="check-row">
              <input type="checkbox" bind:checked={app.connectionForm.send_opencode_session} disabled={app.connectionSaving} />
              <span>Send this conversation's OpenCode session id with chat requests</span>
            </label>
            {#if app.connectionEditorId && app.connectionHasCredentials}
              <label class="check-row">
                <input type="checkbox" bind:checked={app.connectionForm.clear_credentials} disabled={app.connectionSaving} />
                <span>Remove the saved key or environment reference</span>
              </label>
            {/if}

            {#if app.connectionError}
              <p class="alert alert--error" role="alert">{app.connectionError}</p>
            {/if}
          </div>

          <div class="dialog-footer">
            <Button variant="secondary" disabled={app.connectionSaving} onclick={() => app.closeConnectionEditor()}>Cancel</Button>
            <Button variant="primary" type="submit" disabled={!app.online || app.connectionSaving}>{app.connectionSaving ? 'Saving…' : app.connectionEditorId ? 'Save changes' : 'Add connection'}</Button>
          </div>
        </form>
      </div>
    {/snippet}
  </Dialog.Content>
</Dialog.Root>
