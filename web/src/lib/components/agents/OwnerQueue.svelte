<script lang="ts">
  import { onMount } from 'svelte';
  import {
    approveBotMcpApproval,
    applyMemoryProposal,
    denyBotMcpApproval,
    question,
    rejectMemoryProposal,
    resolveCapabilityRequest,
    type QuestionAnswer,
    type QuestionSet
  } from '../../api';
  import { ownerQueueState } from '../../owner-queue-state.svelte';
  import type { RootQueueRow } from '../../agents-console-utils';

  let questionSets = $state<Record<string, QuestionSet | null>>({});
  let questionErrors = $state<Record<string, string>>({});
  let answersText = $state<Record<string, string>>({});
  let answersChoice = $state<Record<string, string>>({});
  let rootAnswers = $state<Record<string, string>>({});
  let drafts = $state<Record<string, { title: string; content: string }>>({});
  let actionError = $state('');
  let pendingKeys = $state<string[]>([]);
  // `ownerQueueState.rows` is already filtered by `queueDecisionRows`; a second
  // kind filter here is what let the two copies drift apart.
  const queueRows = $derived(ownerQueueState.rows);
  const rootQuestions = $derived(queueRows.filter(row => row.item.kind === 'root_question'));
  const decisions = $derived(queueRows.filter(row => row.item.kind !== 'root_question'));

  onMount(() => {
    const detach = ownerQueueState.attach();
    void ownerQueueState.refresh();
    void ownerQueueState.loadQuarantine();
    const refreshQuarantine = () => { if (document.visibilityState === 'visible') void ownerQueueState.loadQuarantine(); };
    const visibility = () => { if (document.visibilityState === 'visible') refreshQuarantine(); };
    window.addEventListener('focus', refreshQuarantine);
    document.addEventListener('visibilitychange', visibility);
    const timer = setInterval(refreshQuarantine, 60_000);
    return () => {
      detach();
      window.removeEventListener('focus', refreshQuarantine);
      document.removeEventListener('visibilitychange', visibility);
      clearInterval(timer);
    };
  });

  $effect(() => {
    for (const row of rootQuestions) {
      const id = row.item.question_id;
      if (!id || Object.prototype.hasOwnProperty.call(questionSets, id)) continue;
      questionSets = { ...questionSets, [id]: null };
      void question(id).then(value => { questionSets = { ...questionSets, [id]: value }; }).catch(cause => {
        questionErrors = { ...questionErrors, [id]: cause instanceof Error ? cause.message : 'Question details are not available.' };
      });
    }
  });

  $effect(() => {
    for (const item of ownerQueueState.quarantine) {
      if (drafts[item.id]) continue;
      drafts = { ...drafts, [item.id]: { title: item.title, content: item.content } };
    }
  });

  function busy(key: string): boolean { return pendingKeys.includes(key); }
  async function perform(key: string, action: () => Promise<void>): Promise<void> {
    pendingKeys = [...pendingKeys, key];
    actionError = '';
    try { await action(); }
    catch (cause) { actionError = cause instanceof Error ? cause.message : 'The queue action could not be completed.'; }
    finally { pendingKeys = pendingKeys.filter(item => item !== key); }
  }

  async function submitRootAnswer(row: RootQueueRow): Promise<void> {
    const text = (rootAnswers[row.item.id] ?? '').trim();
    if (!text) return;
    await perform('root-question:' + row.item.id, async () => {
      await ownerQueueState.answerRootQuestion(row.rootAgentId, row.item.id, text);
      rootAnswers = { ...rootAnswers, [row.item.id]: '' };
    });
  }

  async function submitAnswer(row: RootQueueRow): Promise<void> {
    const questionId = row.item.question_id;
    if (!questionId) return;
    const set = questionSets[questionId];
    if (!set) return;
    const values: QuestionAnswer[] = set.questions.map(item => {
      const text = answersText[item.id]?.trim() ?? '';
      const optionId = answersChoice[item.id] || null;
      return { question_id: item.id, option_id: optionId, text: text || null, skipped: !optionId && !text };
    });
    await perform('question:' + questionId, async () => ownerQueueState.answer(set.id, values));
  }

  function changeDraft(id: string, key: 'title' | 'content', value: string): void {
    drafts = { ...drafts, [id]: { title: drafts[id]?.title ?? '', content: drafts[id]?.content ?? '', [key]: value } };
  }

  async function approveMcp(row: RootQueueRow, approve: boolean): Promise<void> {
    const root = ownerQueueState.roots.find(item => item.id === row.rootAgentId);
    const botId = row.item.bot_id ?? root?.bot_id;
    if (!botId) { actionError = 'The requesting root bot is not available.'; return; }
    const approvalId = row.item.approval_id ?? row.item.id;
    await perform('mcp:' + approvalId, async () => {
      if (approve) await approveBotMcpApproval(botId, approvalId);
      else await denyBotMcpApproval(botId, approvalId);
      await ownerQueueState.refresh();
    });
  }

  async function resolveRequest(row: RootQueueRow, decision: 'grant' | 'deny'): Promise<void> {
    await perform('grant:' + row.item.id, async () => {
      await resolveCapabilityRequest(row.rootAgentId, row.item.id, decision);
      await ownerQueueState.refresh();
    });
  }

  async function resolveProposal(row: RootQueueRow, action: 'apply' | 'reject'): Promise<void> {
    const root = ownerQueueState.roots.find(item => item.id === row.rootAgentId);
    const botId = row.item.bot_id ?? root?.bot_id;
    if (!botId) { actionError = 'The requesting root bot is not available.'; return; }
    await perform('proposal:' + row.item.id, async () => {
      if (action === 'apply') await applyMemoryProposal(botId, row.item.id);
      else await rejectMemoryProposal(botId, row.item.id, 'Rejected from the owner queue.');
      await ownerQueueState.refresh();
    });
  }

  async function promote(itemId: string, updatedAt: number): Promise<void> {
    await perform('quarantine:' + itemId, async () => ownerQueueState.promote(itemId, updatedAt));
  }
  async function editItem(itemId: string): Promise<void> {
    const draft = drafts[itemId];
    if (!draft?.title.trim()) { actionError = 'A title is required.'; return; }
    await perform('quarantine:' + itemId, async () => ownerQueueState.editQuarantine(itemId, draft.title.trim(), draft.content));
  }
  async function reject(itemId: string, title: string): Promise<void> {
    const reason = window.prompt('Reason for rejecting “' + title + '”?');
    if (!reason?.trim()) return;
    await perform('quarantine:' + itemId, async () => ownerQueueState.reject(itemId, reason.trim()));
  }

  function workItemHref(row: RootQueueRow): string {
    const params = new URLSearchParams();
    if (row.item.group_id) params.set('group', row.item.group_id);
    params.set('state', row.item.kind === 'work_blocked' ? 'blocked' : 'review');
    if (row.item.item_id) params.set('item', row.item.item_id);
    return '#/tasks?' + params.toString();
  }
</script>

<main class="owner-queue-page" aria-labelledby="owner-queue-page-heading">
  <header><h1 id="owner-queue-page-heading">Owner queue</h1><p>One card per owner decision. Child questions remain internal to their parent.</p></header>
  {#if ownerQueueState.error}<p role={ownerQueueState.unavailable ? 'status' : 'alert'}>{ownerQueueState.error}</p>{/if}
  {#if ownerQueueState.loading && !ownerQueueState.rows.length}<p role="status">Loading owner queue…</p>
  {:else if ownerQueueState.unavailable}<section class="queue-empty"><h2>Queue not available yet</h2><p>The owner queue endpoint is not available in this server build.</p></section>
  {:else}
    {#if rootQuestions.length}
      <section aria-labelledby="root-questions-heading"><h2 id="root-questions-heading">Questions from the root</h2>
        {#each rootQuestions as row (row.rootAgentId + ':' + row.item.id)}
          {@const questionId = row.item.question_id ?? ''}
          {@const questionSet = questionId ? questionSets[questionId] : null}
          <article class="queue-card" aria-label="Root owner question"><div class="queue-card-heading"><span class="queue-kind">Root question</span><strong>{row.item.reason || 'The root needs your decision.'}</strong></div>
            {#if !questionId}
              <label for={'root-answer-' + row.item.id}>Your answer</label>
              <textarea id={'root-answer-' + row.item.id} value={rootAnswers[row.item.id] ?? ''} oninput={event => (rootAnswers = { ...rootAnswers, [row.item.id]: event.currentTarget.value })}></textarea>
              <button class="btn btn--primary" type="button" disabled={busy('root-question:' + row.item.id) || !(rootAnswers[row.item.id] ?? '').trim()} onclick={() => void submitRootAnswer(row)}>Answer root question</button>
            {:else if questionErrors[questionId]}<p role="alert">Question detail: {questionErrors[questionId]}</p>
            {:else if questionSet}
              {#each questionSet.questions as item (item.id)}
                <fieldset><legend>{item.prompt}</legend>
                  {#if item.options.length}<label for={'answer-option-' + item.id}>Choose an option</label><select id={'answer-option-' + item.id} value={answersChoice[item.id] ?? ''} onchange={event => (answersChoice = { ...answersChoice, [item.id]: event.currentTarget.value })}><option value="">Choose…</option>{#each item.options as option (option.id)}<option value={option.id}>{option.label}</option>{/each}</select>{/if}
                  {#if item.allow_freeform || item.options.length === 0}<label for={'answer-text-' + item.id}>Your answer</label><textarea id={'answer-text-' + item.id} value={answersText[item.id] ?? ''} oninput={event => (answersText = { ...answersText, [item.id]: event.currentTarget.value })}></textarea>{/if}
                </fieldset>
              {/each}
              <button class="btn btn--primary" type="button" disabled={busy('question:' + questionId)} onclick={() => void submitAnswer(row)}>Answer root question</button>
            {:else}<p role="status">Loading question details…</p>{/if}
          </article>
        {/each}
      </section>
    {/if}
    {#if decisions.length}
      <section aria-labelledby="queue-decisions-heading"><h2 id="queue-decisions-heading">Work and access reviews</h2>
        <p class="queue-hint">Work reviews open in the <a class="btn btn--link" href="#/tasks">Work items</a> page, where verification, waiving and cancellation live.</p>
        {#each decisions as row (row.rootAgentId + ':' + row.item.kind + ':' + row.item.id)}
          <article class="queue-card"><div class="queue-card-heading"><span class="queue-kind">{row.item.kind}</span><strong>{row.item.title ?? row.item.group_title ?? row.item.reason}</strong></div><p>{row.item.reason}</p>
            {#if (row.item.kind === 'work_review' || row.item.kind === 'work_blocked') && row.item.item_id}
              <a class="btn btn--secondary" href={workItemHref(row)}>Open in Work items</a>
            {:else if row.item.kind === 'mcp_server_review' || row.item.kind === 'mcp_review'}
              <div class="queue-actions"><button class="btn btn--secondary" type="button" disabled={busy('mcp:' + row.item.id)} onclick={() => void approveMcp(row, true)}>Approve server review</button><button class="btn btn--secondary" type="button" disabled={busy('mcp:' + row.item.id)} onclick={() => void approveMcp(row, false)}>Reject review</button></div>
            {:else if row.item.kind === 'agent_request'}
              <div class="queue-actions"><button class="btn btn--secondary" type="button" disabled={busy('grant:' + row.item.id)} onclick={() => void resolveRequest(row, 'grant')}>Grant capability</button><button class="btn btn--secondary" type="button" disabled={busy('grant:' + row.item.id)} onclick={() => void resolveRequest(row, 'deny')}>Deny request</button></div>
            {:else if row.item.kind === 'memory_proposal' || row.item.kind === 'memory_proposal_expiring'}
              <div class="queue-actions"><button class="btn btn--secondary" type="button" disabled={busy('proposal:' + row.item.id)} onclick={() => void resolveProposal(row, 'apply')}>Apply proposal</button><button class="btn btn--secondary" type="button" disabled={busy('proposal:' + row.item.id)} onclick={() => void resolveProposal(row, 'reject')}>Reject proposal</button></div>
            {:else if row.item.kind === 'memory_proposal_expired'}
              <p>This proposal expired; review it in the memory settings.</p>
            {/if}
          </article>
        {/each}
      </section>
    {/if}
    {#if ownerQueueState.quarantineLoading && !ownerQueueState.quarantine.length}<p role="status">Loading quarantined memories…</p>
    {:else if ownerQueueState.quarantineUnavailable}<section class="queue-empty"><h2>Memory review not available yet</h2><p>{ownerQueueState.quarantineError}</p></section>
    {:else if ownerQueueState.quarantine.length}
      <section aria-labelledby="quarantine-heading"><h2 id="quarantine-heading">Quarantined memories</h2>
        {#each ownerQueueState.quarantine as item (item.id)}
          <article class="queue-card"><label for={'quarantine-title-' + item.id}>Title</label><input id={'quarantine-title-' + item.id} value={drafts[item.id]?.title ?? item.title} oninput={event => changeDraft(item.id, 'title', event.currentTarget.value)} />
            <label for={'quarantine-content-' + item.id}>Content</label><textarea id={'quarantine-content-' + item.id} value={drafts[item.id]?.content ?? item.content} oninput={event => changeDraft(item.id, 'content', event.currentTarget.value)}></textarea>
            <p>{item.kind} · {item.origin} · {item.status} · confidence {item.confidence}</p>
            <div class="queue-actions"><button class="btn btn--secondary" type="button" disabled={busy('quarantine:' + item.id)} onclick={() => void editItem(item.id)}>Save edit</button><button class="btn btn--secondary" type="button" disabled={busy('quarantine:' + item.id)} onclick={() => void promote(item.id, item.updated_at_ms)}>Promote</button><button class="btn btn--secondary" type="button" disabled={busy('quarantine:' + item.id)} onclick={() => void reject(item.id, item.title)}>Reject</button></div>
          </article>
        {/each}
      </section>
    {/if}
    {#if actionError}<p role="alert">{actionError}</p>{/if}
    {#if !rootQuestions.length && !decisions.length && !ownerQueueState.quarantine.length && !ownerQueueState.quarantineLoading && !ownerQueueState.quarantineUnavailable}
      <section class="queue-empty"><h2>No decisions need owner attention</h2><p>The queue is clear.</p></section>
    {/if}
  {/if}
</main>

<style>
  .owner-queue-page { width: min(100%, 70rem); margin: 0 auto; padding: 1.5rem clamp(1rem, 4vw, 3rem) 3rem; }
  .owner-queue-page header h1 { margin: .5rem 0 .25rem; }
  .owner-queue-page header p { color: var(--muted); }
  .owner-queue-page section { margin: 1rem 0; padding: 1rem; border: 1px solid var(--border, #d5d5d5); border-radius: .75rem; }
  .owner-queue-page section h2 { margin-top: 0; }
  .queue-card { margin: .75rem 0; padding: .9rem; border: 1px solid var(--border, #d5d5d5); border-radius: .6rem; }
  .queue-card-heading { display: flex; align-items: center; flex-wrap: wrap; gap: .5rem; }
  .queue-kind { padding: .1rem .45rem; border: 1px solid currentColor; border-radius: 99px; text-transform: capitalize; }
  .queue-card fieldset { display: grid; gap: .35rem; margin: .75rem 0; border: 1px solid var(--border, #d5d5d5); border-radius: .5rem; }
  .queue-card fieldset select, .queue-card textarea, .queue-card input { width: 100%; min-height: 2.4rem; }
  .queue-card textarea { min-height: 5rem; }
  .queue-actions { display: flex; flex-wrap: wrap; gap: .5rem; margin-top: .65rem; }
  .queue-empty { border-style: dashed !important; }
</style>
