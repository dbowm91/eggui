<script lang="ts">
  import { CircleHelp, SkipForward } from '@lucide/svelte';
  import type { QuestionAnswer, QuestionSet } from '../../api';
  import { app } from '../../app-state.svelte';
  import { toasts } from '../../toasts.svelte';
  import Button from '../ui/Button.svelte';

  type Props = {
    set: QuestionSet;
    /** Called after the answers are sent. */
    onanswered?: (answers: QuestionAnswer[]) => void;
  };

  let { set, onanswered }: Props = $props();

  type Draft = { optionId: string | null; text: string };

  const questions = $derived(set.questions);
  const total = $derived(questions.length);
  const busy = $derived(app.questionBusy === set.id);
  const answerError = $derived(app.questionErrorFor(set.id));

  let index = $state(0);
  let drafts = $state<Record<string, Draft>>({});

  const current = $derived(questions[index] ?? null);
  const draft = $derived(current ? (drafts[current.id] ?? { optionId: null, text: '' }) : null);
  const isLast = $derived(index >= total - 1);
  const answeredCount = $derived(
    questions.filter(question => {
      const entry = drafts[question.id];
      return Boolean(entry && (entry.optionId || entry.text.trim()));
    }).length
  );

  function entry(questionId: string): Draft {
    return drafts[questionId] ?? { optionId: null, text: '' };
  }

  function choose(optionId: string): void {
    if (!current) return;
    const previous = entry(current.id);
    // An option and a typed answer are two answers to one question. Picking
    // one clears the other.
    drafts = { ...drafts, [current.id]: { optionId, text: previous.optionId === optionId ? previous.text : '' } };
  }

  function type(text: string): void {
    if (!current) return;
    const previous = entry(current.id);
    drafts = { ...drafts, [current.id]: { optionId: text.trim() ? null : previous.optionId, text } };
  }

  /**
   * Skip the current question and move on. On the last question there is
   * nothing left to move on to, so the answers go to the agent there.
   */
  function skipCurrent(): void {
    if (!current) return;
    drafts = { ...drafts, [current.id]: { optionId: null, text: '' } };
    if (isLast) {
      void send(buildAnswers());
      return;
    }
    index += 1;
  }

  function buildAnswers(): QuestionAnswer[] {
    return questions.map(question => {
      const value = entry(question.id);
      const text = value.text.trim();
      if (!value.optionId && !text) {
        return { question_id: question.id, option_id: null, text: null, skipped: true };
      }
      return {
        question_id: question.id,
        option_id: value.optionId,
        text: text ? text : null,
        skipped: false
      };
    });
  }

  async function send(answers: QuestionAnswer[]): Promise<void> {
    if (busy) return;
    const result = await app.answerQuestion(set.id, answers);
    if (!result?.answered) return;
    if (result.wake_scheduled === false) {
      toasts.info(
        'Your answer was saved. No wake was scheduled because the bot is paused, retired, or unavailable.'
      );
    }
    onanswered?.(answers);
  }

  function sendCurrent(): void {
    void send(buildAnswers());
  }

  function sendAllSkipped(): void {
    void send(
      questions.map(question => ({
        question_id: question.id,
        option_id: null,
        text: null,
        skipped: true
      }))
    );
  }
</script>

<section class="question-card" aria-label="The agent asked you a question">
  <header class="question-head">
    <CircleHelp class="icon" aria-hidden="true" />
    <div class="question-head-copy">
      <strong>
        {total === 1 ? 'The agent asked a question' : `The agent asked ${total} questions`}
      </strong>
      {#if total > 1}
        <span class="question-progress">
          Question {index + 1} of {total} · {answeredCount} answered
        </span>
      {/if}
    </div>
  </header>

  {#if answerError}
    <p class="alert alert--error" role="alert" data-question-answer-error>{answerError}</p>
  {/if}

  {#if current}
    <div class="question-body">
      <p class="question-prompt" dir="auto">{current.prompt}</p>

      {#if current.options.length > 0}
        <div class="question-options" role="group" aria-label="Choose an answer">
          {#each current.options as option (option.id)}
            <button
              type="button"
              class="question-option"
              class:is-selected={draft?.optionId === option.id}
              aria-pressed={draft?.optionId === option.id}
              disabled={busy}
              onclick={() => choose(option.id)}
            >
              {option.label}
            </button>
          {/each}
        </div>
      {/if}

      {#if current.allow_freeform}
        <label class="question-freeform">
          <span class="question-freeform-label">
            {current.options.length > 0 ? 'Or answer in your own words' : 'Your answer'}
          </span>
          <textarea
            class="input question-input"
            rows="2"
            maxlength="2000"
            placeholder="Type your answer…"
            value={draft?.text ?? ''}
            disabled={busy}
            oninput={(event) => type(event.currentTarget.value)}
          ></textarea>
        </label>
      {/if}

      <div class="question-actions">
        <Button
          variant="ghost"
          size="sm"
          label="Skip this question"
          disabled={busy}
          onclick={skipCurrent}
        >
          <SkipForward class="icon-sm" aria-hidden="true" /> Skip
        </Button>
        <span class="question-spacer"></span>
        {#if index > 0}
          <Button variant="ghost" size="sm" disabled={busy} onclick={() => (index -= 1)}>
            Back
          </Button>
        {/if}
        {#if isLast}
          <Button variant="primary" size="sm" disabled={busy} onclick={sendCurrent}>
            {busy ? 'Sending…' : total === 1 ? 'Send answer' : `Send ${total} answers`}
          </Button>
        {:else}
          <Button variant="primary" size="sm" disabled={busy} onclick={() => (index += 1)}>
            Next question
          </Button>
        {/if}
      </div>
    </div>
  {/if}

  {#if total > 1}
    <footer class="question-foot">
      <button class="question-skip-all" type="button" disabled={busy} onclick={sendAllSkipped}>
        Skip all and continue
      </button>
    </footer>
  {/if}
</section>

<style>
  .question-card {
    display: grid;
    gap: 10px;
    padding: 14px;
    border: 1px solid var(--accent);
    border-radius: 14px;
    background: color-mix(in srgb, var(--accent) 6%, var(--surface));
  }

  .question-head {
    display: flex;
    align-items: flex-start;
    gap: 8px;
  }

  .question-head-copy {
    display: grid;
    gap: 2px;
  }

  .question-head-copy strong {
    font-size: var(--fs-base);
  }

  .question-progress {
    font-size: var(--fs-md);
    color: var(--text-muted);
  }

  .question-body {
    display: grid;
    gap: 10px;
  }

  .question-prompt {
    margin: 0;
    font-size: var(--fs-lg);
    line-height: 1.45;
    overflow-wrap: anywhere;
  }

  .question-options {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .question-option {
    border: 1px solid var(--border);
    border-radius: 999px;
    background: var(--surface-raised);
    color: inherit;
    font: inherit;
    font-size: var(--fs-md);
    padding: 6px 12px;
    cursor: pointer;
  }

  .question-option:hover:not(:disabled) {
    border-color: var(--accent);
  }

  .question-option.is-selected {
    border-color: var(--accent);
    background: color-mix(in srgb, var(--accent) 16%, var(--surface));
    font-weight: 600;
  }

  .question-option:disabled {
    cursor: default;
    opacity: 0.6;
  }

  .question-freeform {
    display: grid;
    gap: 4px;
  }

  .question-freeform-label {
    font-size: var(--fs-md);
    color: var(--text-muted);
  }

  .question-input {
    resize: vertical;
    font: inherit;
    font-size: var(--fs-base);
  }

  .question-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .question-spacer {
    flex: 1;
  }

  .question-foot {
    display: flex;
    justify-content: flex-end;
  }

  .question-skip-all {
    border: none;
    background: none;
    padding: 2px 4px;
    font: inherit;
    font-size: var(--fs-md);
    color: var(--text-muted);
    cursor: pointer;
    text-decoration: underline;
  }

  .question-skip-all:hover:not(:disabled) {
    color: var(--accent);
  }
</style>
