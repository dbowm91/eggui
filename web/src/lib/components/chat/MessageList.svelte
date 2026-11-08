<script lang="ts">
  import { AlertCircle, RotateCcw } from '@lucide/svelte';
  import { app } from '../../app-state.svelte';
  import { formatDayDivider, sameCalendarDay } from '../../format';
  import MessageBody from './MessageBody.svelte';
  import MessageItem from './MessageItem.svelte';
  import PluginWidget from './PluginWidget.svelte';
  import MessageSources from './MessageSources.svelte';
  import WorkPanel from './WorkPanel.svelte';

  function terminalLabel(status: string): string {
    if (status === 'cancelled') return 'Response stopped';
    if (status === 'failed') return 'Response failed';
    if (status === 'interrupted') return 'Response interrupted';
    return 'Partial response';
  }

  function startsNewDay(messages: Array<{ created_at_ms: number }>, index: number): boolean {
    if (index === 0) return true;
    return !sameCalendarDay(messages[index - 1].created_at_ms, messages[index].created_at_ms);
  }

  const liveSourceContent = $derived(app.messageSourceText(app.liveText));
  const branchAttachments = $derived(app.branchAttachments());
</script>

<div
  class="message-list"
  bind:this={app.messageListElement}
  onscroll={() => app.handleMessageScroll()}
  role="region"
  aria-label="Conversation messages"
  aria-busy={app.isGenerating}
>
  <div class="message-list-inner">
    {#if app.loadingConversationId && !app.conversationDetail}
      <div class="skeleton skeleton-message"></div>
      <div class="skeleton skeleton-block"></div>
      <div class="skeleton skeleton-block skeleton-block--short"></div>
    {:else if app.conversationDetail}
      {#each app.conversationDetail.messages as message, index (message.id)}
        {#if startsNewDay(app.conversationDetail.messages, index)}
          <div class="message-day" role="separator">
            <span>{formatDayDivider(message.created_at_ms)}</span>
          </div>
        {/if}
        <MessageItem {message} />
      {/each}
    {/if}

    {#if app.isGenerating}
      <article class="message message--assistant streaming-message" aria-label="Assistant message">
        <WorkPanel
          streaming
          startedAt={app.runStartedAt}
          finishedAt={app.runFinishedAt}
          reasoning={app.liveReasoning}
          events={app.workEvents}
        />
        {#if app.liveText}
          <MessageBody
            source={app.liveText}
            messageId={app.activeRun?.id ?? 'live'}
            attachments={branchAttachments}
            streaming
          />
        {/if}
        {#if app.liveWidgets.length}
          <div class="message-plugins">
            {#each app.liveWidgets as widget (widget.widget_id)}
              <PluginWidget {widget} messageId={app.activeRun?.id ?? 'live'} live />
            {/each}
          </div>
        {/if}
        {#if app.liveText}
          <MessageSources content={liveSourceContent} />
        {/if}
      </article>
    {/if}

    {#if app.activeRun && !app.isGenerating && ['cancelled', 'failed', 'interrupted'].includes(app.activeRun.status) && (app.liveText || app.liveReasoning || app.workEvents.length || app.liveWidgets.length)}
      <article class="message message--assistant" aria-label="Partial assistant message">
        <WorkPanel
          startedAt={app.runStartedAt}
          finishedAt={app.runFinishedAt}
          reasoning={app.liveReasoning}
          events={app.workEvents}
        />
        <span class="badge badge--warning">{terminalLabel(app.activeRun.status)}</span>
        <MessageBody
          source={app.liveText}
          messageId={app.activeRun.id}
          attachments={branchAttachments}
        />
        {#if app.liveWidgets.length}
          <div class="message-plugins">
            {#each app.liveWidgets as widget (widget.widget_id)}
              <PluginWidget {widget} messageId={app.activeRun.id} />
            {/each}
          </div>
        {/if}
        <MessageSources content={liveSourceContent} />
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
  </div>
</div>
