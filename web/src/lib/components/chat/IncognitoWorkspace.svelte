<script lang="ts">
  import { AlertCircle, CircleStop, EyeOff, LogOut, RefreshCw, Send } from '@lucide/svelte';
  import { app } from '../../app-state.svelte';
  import { confirmDialog } from '../../confirm.svelte';
  import {
    incognitoBanner,
    incognitoEmptyExplanation,
    incognitoLimitationNote,
    incognitoMessageStatusLabel
  } from '../../incognito';
  import { router } from '../../router.svelte';
  import Button from '../ui/Button.svelte';
  import IncognitoMessage from './IncognitoMessage.svelte';
  import ModelPicker from './ModelPicker.svelte';

  let textarea = $state<HTMLTextAreaElement | undefined>(undefined);
  let focusedSession = '';

  const expiryTime = $derived(
    app.incognitoExpiresAt
      ? new Date(app.incognitoExpiresAt).toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' })
      : ''
  );

  $effect(() => {
    app.incognitoDraft;
    if (!textarea) return;
    textarea.style.height = 'auto';
    textarea.style.height = `${Math.min(textarea.scrollHeight, 220)}px`;
  });

  $effect(() => {
    const sessionId = app.incognitoSessionId;
    if (!sessionId || sessionId === focusedSession || !textarea) return;
    focusedSession = sessionId;
    requestAnimationFrame(() => textarea?.focus());
  });

  $effect(() => {
    app.incognitoMessages.length;
    requestAnimationFrame(() => app.scrollIncognitoLatest());
  });

  function handleKeydown(event: KeyboardEvent) {
    if (event.key === 'Enter' && !event.shiftKey && !event.isComposing) {
      event.preventDefault();
      if (app.canSendIncognito) void app.sendIncognito();
    }
  }

  async function leave() {
    if (app.incognitoMessages.length) {
      const confirmed = await confirmDialog.ask({
        title: 'Leave incognito chat?',
        message: 'This chat is not saved and cannot be recovered. Leaving discards the incognito session immediately.',
        confirmLabel: 'Leave and discard',
        danger: true
      });
      if (!confirmed) return;
    }
    app.leaveIncognito();
    router.navigate('/chat');
  }
</script>

<div class="chat-workspace incognito-workspace" role="region" aria-label="Incognito chat workspace">
  <div class="chat-shell">
    <section class="chat-panel" aria-labelledby="incognito-title">
      <div class="incognito-banner" role="note">
        <EyeOff class="icon-sm" aria-hidden="true" />
        <p>{incognitoBanner}</p>
      </div>

      <header class="chat-header incognito-header">
        <div class="chat-header-main">
          <div class="chat-title-row">
            <EyeOff class="icon-sm" aria-hidden="true" />
            <h1 id="incognito-title">Incognito chat</h1>
            <span class="badge badge--warning">Not saved</span>
          </div>
          <div class="chat-subtitle">
            <span>{app.selectedConnection?.name ?? 'No connection'}</span>
            {#if app.selectedModelId}<span>·</span><span>{app.selectedModelId}</span>{/if}
            {#if expiryTime}<span>·</span><span>Session expires at {expiryTime}</span>{/if}
            <span>·</span><span>Text only</span>
          </div>
        </div>
        <div class="chat-actions">
          <Button
            variant="ghost"
            label="Leave incognito chat"
            title="Leave and discard this incognito chat"
            onclick={() => void leave()}
          >
            <LogOut class="icon-sm" aria-hidden="true" /><span class="context-label">Leave</span>
          </Button>
        </div>
      </header>

      <div class="chat-messages-wrap">
        <div
          class="message-list incognito-message-list"
          bind:this={app.incognitoMessageListElement}
          role="region"
          aria-label="Incognito messages"
          aria-busy={app.incognitoBusy}
        >
          <div class="message-list-inner">
            {#if app.incognitoStarting && !app.incognitoSessionId}
              <div class="skeleton skeleton-message"></div>
              <div class="skeleton skeleton-block"></div>
              <div class="skeleton skeleton-block skeleton-block--short"></div>
            {:else if !app.incognitoSessionId && app.incognitoNotice}
              <div class="alert alert--warning incognito-notice" role="status">
                <AlertCircle class="icon" aria-hidden="true" />
                <div>
                  <p>{app.incognitoNotice}</p>
                  <Button
                    variant="secondary"
                    size="sm"
                    disabled={app.incognitoStarting}
                    onclick={() => void app.startIncognito()}
                  >
                    <RefreshCw class="icon-sm" aria-hidden="true" /> Start a new incognito chat
                  </Button>
                </div>
              </div>
            {:else if !app.incognitoSessionId && app.incognitoError}
              <div class="alert alert--error" role="alert">
                <AlertCircle class="icon" aria-hidden="true" />
                <div>
                  <p>{app.incognitoError}</p>
                  <Button
                    variant="secondary"
                    size="sm"
                    disabled={app.incognitoStarting}
                    onclick={() => void app.startIncognito()}
                  >
                    <RefreshCw class="icon-sm" aria-hidden="true" /> Try again
                  </Button>
                </div>
              </div>
            {:else if app.incognitoSessionId && !app.incognitoMessages.length && !app.incognitoBusy}
              <div class="empty-state incognito-empty">
                <EyeOff class="icon" aria-hidden="true" />
                <h2>Incognito chat</h2>
                <p>{incognitoEmptyExplanation}</p>
                <p class="hint">{incognitoLimitationNote}</p>
              </div>
            {:else if !app.incognitoSessionId}
              <p class="hint incognito-status-note" role="status">Preparing a fresh incognito session…</p>
            {/if}

            {#each app.incognitoMessages as message (message.id)}
              <IncognitoMessage {message} />
            {/each}

            {#if app.incognitoBusy}
              <article class="message message--assistant streaming-message" aria-label="EggUI is responding in incognito">
                <div class="message-meta">
                  <span class="message-role">EggUI</span>
                  <span class="streaming-status"><span class="typing-dot"></span> Generating</span>
                </div>
                {#if app.incognitoLiveReasoning}
                  <details class="work-panel is-live">
                    <summary><span class="work-summary-label">Thinking</span></summary>
                    <div class="work-body">
                      <section class="work-section" aria-label="Thinking">
                        <p class="work-reasoning" dir="auto">{app.incognitoLiveReasoning}</p>
                      </section>
                    </div>
                  </details>
                {/if}
                {#if app.incognitoLiveText}
                  <div class="markdown" dir="auto">{@html app.renderMessage(app.incognitoLiveText)}</div>
                {:else}
                  <p class="hint">Waiting for the first response…</p>
                {/if}
              </article>
            {/if}

            {#if app.incognitoSessionId && app.incognitoError}
              <div class="alert alert--error" role="alert">
                <AlertCircle class="icon" aria-hidden="true" />
                <div><p>{app.incognitoError}</p></div>
              </div>
            {/if}

            {#if !app.incognitoBusy && app.incognitoLastStatus && app.incognitoLastStatus !== 'complete'}
              <p class="hint incognito-status-note" role="status">
                {incognitoMessageStatusLabel(app.incognitoLastStatus)}
              </p>
            {/if}
          </div>
        </div>
      </div>

      <div class="chat-footer">
        <div class="chat-footer-inner">
          <form class="composer incognito-composer" onsubmit={(event) => void app.sendIncognito(event)}>
            <label class="sr-only" for="incognito-draft">Incognito message</label>
            <textarea
              id="incognito-draft"
              class="composer-textarea"
              bind:this={textarea}
              bind:value={app.incognitoDraft}
              onkeydown={handleKeydown}
              rows="1"
              maxlength={app.incognitoLimits?.max_input_bytes ?? 1048576}
              placeholder={app.incognitoSessionId ? 'Ask in this incognito session…' : 'Start a new incognito chat to type…'}
              disabled={!app.incognitoSessionId || app.incognitoStarting}
              aria-describedby="incognito-limits"
            ></textarea>

            <div class="composer-toolbar">
              <ModelPicker />
              <span class="composer-toolbar-spacer"></span>
              {#if app.incognitoBusy}
                <Button
                  variant="danger"
                  size="icon"
                  label={app.incognitoStopping ? 'Stopping incognito response' : 'Stop incognito response'}
                  title={app.incognitoStopping ? 'Stopping…' : 'Stop incognito response'}
                  class="send-button"
                  disabled={app.incognitoStopping || !app.incognitoRunId}
                  onclick={() => void app.stopIncognito()}
                >
                  <CircleStop class="icon" aria-hidden="true" />
                </Button>
              {:else}
                <Button
                  variant="primary"
                  type="submit"
                  size="icon"
                  label="Send incognito message"
                  title="Send incognito message"
                  class="send-button"
                  disabled={!app.canSendIncognito}
                >
                  <Send class="icon" aria-hidden="true" />
                </Button>
              {/if}
            </div>

            <p class="hint" id="incognito-limits">{incognitoLimitationNote}</p>
            {#if !app.connections.length}
              <p class="hint composer-connect">
                No model connection configured. <a href="#/connections">Open connections</a> before sending.
              </p>
            {:else if !app.selectedModelId}
              <p class="hint composer-connect">Choose a model to send this message.</p>
            {/if}
          </form>
        </div>
      </div>
    </section>
  </div>
</div>
