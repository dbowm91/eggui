import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';

vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return {
    ...actual,
    answerQuestion: vi.fn()
  };
});

import QuestionCard from './QuestionCard.svelte';
import ToastRegion from '../ui/ToastRegion.svelte';
import * as api from '../../api';
import { app } from '../../app-state.svelte';
import { toasts } from '../../toasts.svelte';
import { ApiRequestError, type QuestionSet } from '../../api';

function set(overrides: Partial<QuestionSet> = {}): QuestionSet {
  return {
    id: 'q-set-1',
    run_id: 'run-1',
    conversation_id: 'conv-1',
    created_at_ms: 1,
    questions: [
      {
        id: 'q1',
        prompt: 'Which runtime should I target?',
        options: [
          { id: 'q1o1', label: 'Linux VM' },
          { id: 'q1o2', label: 'Local machine' }
        ],
        allow_freeform: true,
        allow_skip: true
      }
    ],
    ...overrides
  };
}

describe('question card', () => {
  beforeEach(() => {
    toasts.clear();
    vi.mocked(api.answerQuestion).mockResolvedValue({ answered: true });
    app.pendingQuestions = {};
    app.questionErrors = {};
    app.questionBusy = '';
  });

  afterEach(() => {
    cleanup();
    toasts.clear();
  });

  it('shows the question and its options', () => {
    renderQuestionCard(set());
    expect(screen.getByText('Which runtime should I target?')).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Linux VM' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Local machine' })).toBeTruthy();
  });

  it('sends the chosen option as the answer', async () => {
    renderQuestionCard(set());
    await fireEvent.click(screen.getByRole('button', { name: 'Linux VM' }));
    await fireEvent.click(screen.getByRole('button', { name: 'Send answer' }));
    expect(api.answerQuestion).toHaveBeenCalledWith('q-set-1', [
      { question_id: 'q1', option_id: 'q1o1', text: null, skipped: false }
    ]);
  });

  it('sends a typed answer', async () => {
    renderQuestionCard(set());
    const input = screen.getByPlaceholderText('Type your answer…');
    await fireEvent.input(input, { target: { value: 'A third option' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Send answer' }));
    expect(api.answerQuestion).toHaveBeenCalledWith('q-set-1', [
      { question_id: 'q1', option_id: null, text: 'A third option', skipped: false }
    ]);
  });

  it('sends a skipped question when nothing was answered', async () => {
    renderQuestionCard(set());
    await fireEvent.click(screen.getByRole('button', { name: 'Send answer' }));
    expect(api.answerQuestion).toHaveBeenCalledWith('q-set-1', [
      { question_id: 'q1', option_id: null, text: null, skipped: true }
    ]);
  });

  it('skips one question and moves to the next', async () => {
    const questions = set({
      questions: [
        { id: 'q1', prompt: 'First?', options: [{ id: 'q1o1', label: 'One' }], allow_freeform: true, allow_skip: true },
        { id: 'q2', prompt: 'Second?', options: [], allow_freeform: true, allow_skip: true }
      ]
    });
    renderQuestionCard(questions);
    await fireEvent.click(screen.getByRole('button', { name: 'Skip this question' }));
    expect(screen.getByText('Second?')).toBeTruthy();
    expect(api.answerQuestion).not.toHaveBeenCalled();
  });

  it.each([
    ['question_not_pending', 'This question was already answered.'],
    ['question_expired', 'This question has expired.']
  ])('announces %s answer errors accessibly', async (code, message) => {
    vi.mocked(api.answerQuestion).mockRejectedValueOnce(new ApiRequestError(409, code, message));
    renderQuestionCard(set());

    await fireEvent.click(screen.getByRole('button', { name: 'Send answer' }));
    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toContain(message);
    expect(alert.getAttribute('data-question-answer-error')).not.toBeNull();
  });

  it.each([
    { label: 'true', result: { answered: true, wake_scheduled: true }, showNotice: false },
    { label: 'false', result: { answered: true, wake_scheduled: false }, showNotice: true },
    { label: 'absent', result: { answered: true }, showNotice: false }
  ])('announces a saved answer only when wake_scheduled is $label', async ({ result, showNotice }) => {
    const notice = 'Your answer was saved. No wake was scheduled because the bot is paused, retired, or unavailable.';
    vi.mocked(api.answerQuestion).mockResolvedValueOnce(result);
    render(ToastRegion);
    const onanswered = vi.fn();
    render(QuestionCard, { props: { set: set(), onanswered } });

    await fireEvent.click(screen.getByRole('button', { name: 'Send answer' }));
    await vi.waitFor(() => expect(onanswered).toHaveBeenCalledWith([
      { question_id: 'q1', option_id: null, text: null, skipped: true }
    ]));
    if (showNotice) {
      const status = await screen.findByRole('status');
      expect(status.textContent).toContain(notice);
    } else {
      expect(screen.queryByText(notice)).toBeNull();
    }
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('works through several questions and can skip them all', async () => {
    const questions = set({
      questions: [
        { id: 'q1', prompt: 'First?', options: [{ id: 'q1o1', label: 'One' }], allow_freeform: true, allow_skip: true },
        { id: 'q2', prompt: 'Second?', options: [], allow_freeform: true, allow_skip: true }
      ]
    });
    renderQuestionCard(questions);
    expect(screen.getByText('Question 1 of 2 · 0 answered')).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: 'Next question' }));
    expect(screen.getByText('Second?')).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: 'Skip all and continue' }));
    expect(api.answerQuestion).toHaveBeenCalledWith('q-set-1', [
      { question_id: 'q1', option_id: null, text: null, skipped: true },
      { question_id: 'q2', option_id: null, text: null, skipped: true }
    ]);
  });
});

function renderQuestionCard(questions: QuestionSet) {
  return render(QuestionCard, { props: { set: questions } });
}
