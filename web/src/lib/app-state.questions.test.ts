import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';

vi.mock('./api', async importOriginal => {
  const actual = await importOriginal<typeof import('./api')>();
  return {
    ...actual,
    conversationQuestions: vi.fn(),
    answerQuestion: vi.fn()
  };
});

import * as api from './api';
import { app } from './app-state.svelte';
import QuestionCard from './components/chat/QuestionCard.svelte';
import type { PendingQuestion, QuestionSet } from './api';

/**
 * The wire shape the server actually sends for a free-form question: the
 * empty options list is omitted rather than sent as [].
 */
type WireQuestion = Omit<PendingQuestion, 'options'> & { options?: PendingQuestion['options'] };
type WireSet = Omit<QuestionSet, 'questions'> & { questions: WireQuestion[] };

function freeformSet(): WireSet {
  return {
    id: 'q-set-freeform',
    run_id: 'run-1',
    conversation_id: 'conv-1',
    created_at_ms: 1,
    questions: [
      { id: 'q1', prompt: 'What would you like to call me?', allow_freeform: true, allow_skip: true }
    ]
  };
}

describe('Chat M022 — a pending question survives a reload', () => {
  beforeEach(() => {
    vi.mocked(api.answerQuestion).mockResolvedValue({ answered: true });
    vi.mocked(api.conversationQuestions).mockResolvedValue([]);
    app.pendingQuestions = {};
    app.questionBusy = '';
    app.selectedConversationId = '';
    localStorage.clear();
  });

  afterEach(() => {
    cleanup();
    app.pendingQuestions = {};
    app.questionBusy = '';
    app.selectedConversationId = '';
    localStorage.clear();
    vi.restoreAllMocks();
  });

  it('gives the card an empty options list when the server omitted it', async () => {
    // The server omits an empty options list, so a question the agent asked
    // without choices arrives without the key the card reads.
    vi.mocked(api.conversationQuestions).mockResolvedValue([freeformSet() as unknown as QuestionSet]);

    await app.loadPendingQuestions('conv-1');

    const stored = app.pendingQuestions['q-set-freeform'];
    expect(stored).toBeTruthy();
    expect(stored?.questions[0]?.options).toEqual([]);
  });

  it('renders the reloaded free-form question and sends the answer', async () => {
    vi.mocked(api.conversationQuestions).mockResolvedValue([freeformSet() as unknown as QuestionSet]);
    await app.loadPendingQuestions('conv-1');
    app.selectedConversationId = 'conv-1';

    const set = app.pendingQuestionList[0];
    expect(set).toBeTruthy();
    render(QuestionCard, { props: { set: set as QuestionSet } });

    expect(screen.getByText('What would you like to call me?')).toBeTruthy();
    const input = screen.getByPlaceholderText('Type your answer…');
    await fireEvent.input(input, { target: { value: 'Call me Pip.' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Send answer' }));

    expect(api.answerQuestion).toHaveBeenCalledWith('q-set-freeform', [
      { question_id: 'q1', option_id: null, text: 'Call me Pip.', skipped: false }
    ]);
  });
});