<script lang="ts">
  import { AlertCircle, RotateCcw } from '@lucide/svelte';
  import { app } from '../../app-state.svelte';
  import MessageItem from './MessageItem.svelte';

  function terminalLabel(status: string): string {
    if (status === 'cancelled') return 'Response stopped';
    if (status === 'failed') return 'Response failed';
    if (status === 'interrupted') return 'Response interrupted';
    return 'Partial response';
  }
</script>

<div
  class="message-list"
  bind:this={app.messageListElement}
  onscroll={() => app.handleMessageScroll()}
  aria-label="Conversation messages"
  aria-busy={app.isGenerating}
>
  <div class="message-list-inner">
    {#if app.loadingConversationId && !app.conversationDetail}
      <div class="skeleton skeleton-message"></div>
      <div class="skeleton skeleton-block"></div>
      <div class="skeleton skeleton-block skeleton-block--short"></div>
    {:else if app.conversationDetail}
      {#each app.conversationDetail.messages as message (message.id)}
        <MessageItem {message} />
      {/each}
    {/if}

    {#if app.isGenerating}
      <article class="message message--assistant streaming-message" aria-label="EggUI is responding">
        <div class="message-meta">
          <span class="message-role">EggUI</span>
          <span class="streaming-status"><span class="typing-dot"></span> Generating</span>
        </div>
        {#if app.toolActivity}
          <p class="hint" role="status">{app.toolActivity}</p>
        {/if}
        {#if app.liveReasoning}
          <details class="message-reasoning">
            <summary>Reasoning</summary>
            <p>{app.liveReasoning}</p>
          </details>
        {/if}
        {#if app.liveText}
          <div class="markdown">{@html app.liveMarkdown}</div>
        {:else}
          <p class="hint">Waiting for the first response…</p>
        {/if}
      </article>
    {/if}

    {#if !app.isGenerating && app.activeRun?.status === 'completed' && app.liveReasoning}
      <article class="message message--assistant" aria-label="Provider reasoning">
        <details class="message-reasoning">
          <summary>Provider reasoning</summary>
          <p>{app.liveReasoning}</p>
        </details>
      </article>
    {/if}

    {#if app.activeRun && !app.isGenerating && ['cancelled', 'failed', 'interrupted'].includes(app.activeRun.status) && app.liveText}
      <article class="message message--assistant" aria-label="Partial response">
        <div class="message-meta">
          <span class="message-role">EggUI</span>
          <span class="badge badge--warning">{terminalLabel(app.activeRun.status)}</span>
        </div>
        <div class="markdown">{@html app.liveMarkdown}</div>
      </article>
    {/if}

    {#if app.runError}
      <div class="alert alert--error" role="alert">
        <AlertCircle class="icon" aria-hidden="true" />
        <div>
          <p class="run-error-message">{app.runError}</p>
          {#if app.activeRun?.status === 'failed'}
            <button class="btn btn--secondary btn--sm retry-button" type="button" onclick={() => void app.retryLastRun()}>
              <RotateCcw class="icon-sm" aria-hidden="true" /> Retry response
            </button>
          {/if}
        </div>
      </div>
    {/if}

    {#if !app.isGenerating && !app.conversationDetail?.messages.length && !app.runError}
      <div class="empty-state message-empty">
        <h2>Start the conversation</h2>
        <p>Ask a question below. Your provider key stays on this machine.</p>
      </div>
    {/if}
  </div>
</div>
