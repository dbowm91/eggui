<script lang="ts">
  import { AlertCircle, RotateCcw } from '@lucide/svelte';
  import { app } from '../../app-state.svelte';
  import { formatDayDivider, sameCalendarDay } from '../../format';
  import { DEFAULT_WIDGET_HEIGHT } from '../../plugins';
  import LazyMount from './LazyMount.svelte';
  import MessageBody from './MessageBody.svelte';
  import MessageItem from './MessageItem.svelte';
  import PluginWidget from './PluginWidget.svelte';
  import WidgetReadyCard from './WidgetReadyCard.svelte';
  import MessageSources from './MessageSources.svelte';
  import QuestionCard from './QuestionCard.svelte';
  import WorkPanel from './WorkPanel.svelte';
  import ArchivedTranscriptDialog from './ArchivedTranscriptDialog.svelte';

  let archivedDialogOpen = $state(false);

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
  // A bot wake brief is context, not a turn: it stays in the transcript the
  // model reads and never reaches the chat.
  const visible = $derived(app.visibleMessages);

  /**
   * One mount per widget per run: the terminal partial article renders live
   * widgets only when no stored message already owns them.
   *
   * A `failed` run can commit a partial assistant message (the store commits on
   * some failure codes), and that stored message is then the final container.
   * We filter the widget ids already present in the committed messages rather
   * than suppress the whole article: a widget id is the tool-call id, so the
   * filter is exact per widget, and a failed run with no committed message
   * still renders its widget once from the live parts. Cancelled and
   * interrupted runs never commit a message, so nothing is filtered there.
   */
  const terminalWidgets = $derived.by(() => {
    if (!app.liveWidgets.length) return [];
    const committed = new Set<string>();
    for (const message of app.conversationDetail?.messages ?? []) {
      if (message.role !== 'assistant') continue;
      for (const widget of app.messageWidgets(message.content_json)) {
        committed.add(widget.widget_id);
      }
    }
    if (!committed.size) return app.liveWidgets;
    return app.liveWidgets.filter(widget => !committed.has(widget.widget_id));
  });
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
    {:else if !app.selectedConversationId && !app.conversationDetail && !app.loadingConversationId && !app.isGenerating && !app.booting}
      <section class="chat-onboarding" aria-labelledby="chat-onboarding-title">
        {#if app.connections.length === 0}
          <h1 id="chat-onboarding-title">Welcome to EggUI</h1>
          <p>Connect a model provider to start a conversation. Your provider credentials stay on this device.</p>
          <a class="btn btn--primary" href="#/connections">Connect a provider</a>
        {:else if !app.selectedConnectionId || !app.selectedModelId}
          <h1 id="chat-onboarding-title">Choose a model to begin</h1>
          <p>Your connection is ready. Select a model in Connections, then return here to start chatting.</p>
          <a class="btn btn--primary" href="#/connections">Choose a model</a>
        {:else}
          <h1 id="chat-onboarding-title">Start a conversation</h1>
          <p>Your workspace is ready. Write a message below when you’re ready.</p>
        {/if}
      </section>
    {:else if app.conversationDetail}
      {#if app.effectiveContext && app.effectiveContext.archived_messages > 0}
        <div class="message-day" role="separator">
          <span>{app.effectiveContext.archived_messages} earlier turns summarized</span>
          <button class="btn btn--ghost btn--sm" type="button" onclick={() => archivedDialogOpen = true}>View archived</button>
        </div>
      {/if}
      {#each visible as message, index (message.id)}
        {#if startsNewDay(visible, index)}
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
              <WidgetReadyCard {widget} />
            {/each}
          </div>
        {/if}
        {#if app.liveText}
          <MessageSources content={liveSourceContent} />
        {/if}
      </article>
    {/if}

    {#each app.pendingQuestionList as pending (pending.id)}
      <QuestionCard set={pending} />
    {/each}

    {#if app.activeRun && !app.isGenerating && ['cancelled', 'failed', 'interrupted'].includes(app.activeRun.status) && (app.liveText || app.liveReasoning || app.workEvents.length || terminalWidgets.length)}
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
        {#if terminalWidgets.length}
          <div class="message-plugins">
            {#each terminalWidgets as widget (widget.widget_id)}
              <LazyMount
                height={DEFAULT_WIDGET_HEIGHT}
                label="Loading plugin widget"
                mountKey={`partial:${app.activeRun.id}:${widget.widget_id}`}
              >
                <PluginWidget {widget} messageId={app.activeRun.id} />
              </LazyMount>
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
            <button class="btn btn--secondary btn--sm retry-button" type="button" disabled={app.isGenerating || app.submitting} onclick={() => void app.retryLastRun()}>
              <RotateCcw class="icon-sm" aria-hidden="true" /> Retry response
            </button>
          {/if}
        </div>
      </div>
    {/if}
  </div>
</div>
{#if app.conversationDetail}
  <ArchivedTranscriptDialog
    open={archivedDialogOpen}
    conversationId={app.selectedConversationId}
    branchId={app.conversationDetail.conversation.selected_branch_id}
    onClose={() => archivedDialogOpen = false}
  />
{/if}
