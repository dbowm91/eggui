<script lang="ts">
  import { onDestroy, onMount, tick } from 'svelte';
  import { X } from '@lucide/svelte';
  import { patchConversation } from '../../api';
  import { app } from '../../app-state.svelte';
  import { router } from '../../router.svelte';
  import { spaceState } from '../../space-state.svelte';
  import { createPageChat, getPage, listPageChats, restorePageRevision } from '../../space-api';
  import { buildReceipt, type PageReceipt } from './page-receipt';
  import MessageList from '../chat/MessageList.svelte';
  import PageComposer from './PageComposer.svelte';

  /**
   * Space M007: the agent beside the page.
   *
   * The pane owns a conversation selection for as long as it is open, and it
   * gives the selection back when it closes. The page stays the primary
   * surface: the route never leaves the page.
   */
  let {
    pageId,
    instruction = '',
    onInstructionHandled = null,
    onClose
  }: {
    pageId: string;
    instruction?: string;
    onInstructionHandled?: (() => void) | null;
    onClose: () => void;
  } = $props();

  /**
   * The rule the page chat runs under. A change request produces a proposal,
   * not a write, and the rule is written into the chat's own instructions
   * once so the model reads it with every run.
   */
  const CHANGE_RULE = 'A change request must produce a proposal, not a write: propose the complete revised body with the page propose action and never edit the page head directly.';
  const PROPOSE_MARKER = 'propose the complete revised body';
  const terminalStatuses = ['completed', 'cancelled', 'failed', 'interrupted'];

  let draft = $state('');
  let chatId = $state('');
  let previousConversationId = $state('');
  let receipt = $state<PageReceipt | null>(null);
  let error = $state('');
  let opening = $state(true);
  let undoing = $state(false);
  /** The head a run started from: the receipt is measured against it. */
  let runHead = $state<{ revision: number; body: string } | null>(null);
  let settledRunId = $state('');
  let unloading = false;
  let composerInput = $state<HTMLTextAreaElement | null>(null);

  onMount(() => {
    const markUnloading = () => {
      unloading = true;
    };
    window.addEventListener('beforeunload', markUnloading);
    void openPane();
    return () => window.removeEventListener('beforeunload', markUnloading);
  });

  onDestroy(() => {
    void releasePane();
  });

  // The instruction a section asks for arrives from outside the pane, so the
  // composer takes the text and the focus.
  $effect(() => {
    const text = instruction;
    if (!text) return;
    draft = text;
    onInstructionHandled?.();
    // The section menu takes the focus back when it closes, so the composer
    // is focused once the menu is gone.
    void tick().then(() => {
      requestAnimationFrame(() => requestAnimationFrame(() => composerInput?.focus()));
    });
  });

  // A run that settles is the review moment: the head is read and the
  // receipt is built.
  $effect(() => {
    const run = app.activeRun;
    if (!run || !terminalStatuses.includes(run.status)) return;
    if (settledRunId === run.id) return;
    settledRunId = run.id;
    void settleRun(run.id);
  });

  async function openPane(): Promise<void> {
    opening = true;
    error = '';
    previousConversationId = app.selectedConversationId;
    try {
      const chats = await listPageChats(pageId);
      const chat = chats.length ? chats[0] : await createPageChat(pageId);
      chatId = chat.id;
      await app.leaseConversation(chat.id);
      await ensureChangeRule(chat.id);
      // The details column lists the page's chats, so it has to learn about
      // the chat the pane just opened.
      await spaceState.loadPageChats();
    } catch (cause) {
      error = cause instanceof Error ? cause.message : 'A chat for this page could not be opened.';
    } finally {
      opening = false;
    }
  }

  /**
   * Put the change rule in the chat's instructions, once.
   *
   * The rule is also shown in the pane, so a refused write costs the owner
   * nothing: the sentence they can read is the sentence the model reads.
   */
  async function ensureChangeRule(id: string): Promise<void> {
    const current = app.conversationDetail?.conversation.instructions ?? '';
    if (current.includes(PROPOSE_MARKER)) return;
    try {
      const next = current.trim() ? current.trim() + '\n\n' + CHANGE_RULE : CHANGE_RULE;
      await patchConversation(id, { instructions: next });
      await app.refreshCurrentConversation();
    } catch {
      // The rule is shown in the pane.
    }
  }

  /**
   * Give the selection back.
   *
   * A route that names a conversation owns the selection now, and an app
   * that is unloading has no use for it, so the lease is released without
   * touching the selection in both cases.
   */
  async function releasePane(): Promise<void> {
    const routeOwns = router.route.name === 'chat' && Boolean(router.route.conversationId);
    if (unloading || routeOwns || app.selectedConversationId !== chatId) {
      await app.releaseConversationLease(null);
      return;
    }
    await app.releaseConversationLease(previousConversationId);
  }

  async function send(): Promise<void> {
    const text = draft.trim();
    if (!text || app.isGenerating) return;
    error = '';
    const page = spaceState.current;
    runHead = page ? { revision: page.revision, body: page.body_md } : null;
    receipt = null;
    const sent = await app.sendText(text);
    if (!sent) {
      error = app.runError || 'The message could not be sent.';
      runHead = null;
      return;
    }
    draft = '';
  }

  async function settleRun(runId: string): Promise<void> {
    const before = runHead;
    runHead = null;
    if (!before) return;
    try {
      const head = await getPage(pageId);
      const author = head.revision === before.revision
        ? 'The agent'
        : await spaceState.describeHeadAuthor(pageId);
      receipt = buildReceipt({
        runId,
        previousRevision: before.revision,
        previousBody: before.body,
        revision: head.revision,
        body: head.body_md,
        author
      });
    } catch {
      // A receipt that cannot be read is no receipt. The poll still sees the
      // write and the page still updates.
    }
  }

  async function undo(): Promise<void> {
    if (!receipt || !receipt.changed || receipt.undone || undoing) return;
    undoing = true;
    error = '';
    try {
      const head = await getPage(pageId);
      if (head.revision !== receipt.revision) {
        error = 'The page changed again after this receipt. Reload the page before undoing.';
        return;
      }
      const restored = await restorePageRevision(pageId, receipt.previousRevision, receipt.revision);
      await spaceState.adoptHead(restored);
      receipt = { ...receipt, undone: true, revision: restored.revision };
    } catch (cause) {
      error = cause instanceof Error ? cause.message : 'The write could not be undone.';
    } finally {
      undoing = false;
    }
  }
</script>

<section class="page-agent-pane" aria-label="Agent beside the page">
  <header class="page-agent-pane-head">
    <div class="page-agent-pane-title">
      <h2>Agent</h2>
      <p class="page-agent-pane-rule">A change request produces a proposal, not a write.</p>
    </div>
    <button class="btn btn--secondary btn--sm" type="button" aria-label="Close the agent pane" onclick={onClose}>
      <X size={14} aria-hidden="true" />
    </button>
  </header>

  {#if opening}
    <p class="page-agent-pane-status" role="status">Opening the page chat…</p>
  {:else}
    <div class="page-agent-pane-turns">
      <MessageList />
    </div>
    {#if error}<p class="page-agent-pane-error" role="alert">{error}</p>{/if}
    {#if receipt}
      <section class="page-agent-receipt" aria-label="What the agent did">
        <h3>{receipt.undone ? 'The write was undone' : receipt.changed ? 'The agent wrote to this page' : 'The agent answered without changing the page'}</h3>
        {#if receipt.changed}
          <p class="page-agent-receipt-meta">
            {receipt.author} wrote revision {receipt.revision}, from revision {receipt.previousRevision}.
          </p>
          {#if receipt.outputCapped}<p class="page-agent-receipt-cut" role="note">Diff output was capped at 2,000 changed lines for performance.</p>{/if}
          {#if receipt.lines.length}
            <ul class="page-agent-diff" aria-label="Agent write diff">
              {#each receipt.lines as line, index (line.kind + '-' + index)}
                <li class={'page-agent-diff-line page-agent-diff-line--' + line.kind}>
                  <span>{line.kind === 'added' ? 'Added' : 'Removed'}</span><code>{line.text || ' '}</code>
                </li>
              {/each}
            </ul>
          {:else}<p class="page-agent-receipt-meta">No line changes.</p>{/if}
          {#if !receipt.undone}
            <button class="btn btn--secondary btn--sm" type="button" disabled={undoing} onclick={() => void undo()}>
              {undoing ? 'Undoing…' : 'Undo'}
            </button>
          {/if}
        {:else}
          <p class="page-agent-receipt-meta">Nothing was written to the page.</p>
        {/if}
      </section>
    {/if}
    <PageComposer
      {draft}
      onDraftChange={(value) => (draft = value)}
      onSend={() => void send()}
      onStop={() => void app.stopGeneration()}
      onInputReady={(element) => (composerInput = element)}
    />
  {/if}
</section>

<style>
  .page-agent-pane { display: flex; flex-direction: column; min-width: 0; min-height: 0; overflow: hidden; border-left: 1px solid var(--border, rgba(127,127,127,.22)); background: var(--surface, transparent); }
  .page-agent-pane-head { display: flex; align-items: flex-start; justify-content: space-between; gap: .5rem; padding: .6rem .6rem .4rem; }
  .page-agent-pane-title { min-width: 0; }
  .page-agent-pane-title h2 { margin: 0; font-size: var(--fs-lg); }
  .page-agent-pane-rule { margin: .15rem 0 0; color: var(--muted, #a1a1aa); font-size: var(--fs-md); }
  .page-agent-pane-status { margin: 0; padding: .6rem; color: var(--muted, #a1a1aa); font-size: var(--fs-base); }
  .page-agent-pane-turns { flex: 1; min-height: 0; overflow: auto; padding: 0 .6rem; }
  .page-agent-pane-error { margin: 0; padding: .35rem .6rem; color: var(--danger, #b33); font-size: var(--fs-base); }
  .page-agent-receipt { display: grid; gap: .35rem; padding: .5rem .6rem; border-top: 1px solid var(--border, rgba(127,127,127,.22)); background: color-mix(in srgb, var(--accent) 7%, transparent); }
  .page-agent-receipt h3 { margin: 0; font-size: var(--fs-base); }
  .page-agent-receipt-meta { margin: 0; color: var(--muted, #a1a1aa); font-size: var(--fs-md); }
  .page-agent-receipt-cut { margin: 0; color: var(--muted, #a1a1aa); font-size: var(--fs-md); }
  .page-agent-diff { display: grid; gap: .15rem; max-height: 12rem; margin: 0; padding: 0; overflow: auto; list-style: none; font-size: var(--fs-md); }
  .page-agent-diff-line { display: grid; grid-template-columns: 4.2rem minmax(0, 1fr); gap: .35rem; }
  .page-agent-diff-line span { color: var(--text-muted, #888); }
  .page-agent-diff-line code { overflow-wrap: anywhere; white-space: pre-wrap; }
  .page-agent-diff-line--added span { color: #268b48; }
  .page-agent-diff-line--removed span { color: var(--danger, #b33); }
</style>
