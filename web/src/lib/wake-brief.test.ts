import { describe, expect, it } from 'vitest';
import { isWakeBrief, messageText, visibleMessages, WAKE_BRIEF_MARKER } from './wake-brief';
import type { Message } from './api';

function message(role: string, text: string): Message {
  return {
    id: `m-${role}-${text.slice(0, 8)}`,
    conversation_id: 'conv-1',
    branch_id: 'branch-1',
    parent_id: null,
    role,
    content_json: JSON.stringify([{ type: 'text', text }]),
    created_at_ms: 1
  };
}

describe('wake brief', () => {
  it('reads the stored text of a message', () => {
    expect(messageText(JSON.stringify([{ type: 'text', text: 'hello' }]))).toBe('hello');
    expect(messageText('not json')).toBe('');
  });

  it('recognizes a bot wake brief', () => {
    expect(isWakeBrief(message('user', `${WAKE_BRIEF_MARKER}\n## Standing instructions`))).toBe(true);
  });

  it('does not treat an owner turn as a wake brief', () => {
    expect(isWakeBrief(message('user', 'What is the plan?'))).toBe(false);
  });

  it('does not treat an assistant turn as a wake brief', () => {
    expect(isWakeBrief(message('assistant', `${WAKE_BRIEF_MARKER}\n`))).toBe(false);
  });

  it('keeps the brief in the transcript but out of the chat', () => {
    const messages = [
      message('user', 'Morning'),
      message('user', `${WAKE_BRIEF_MARKER}\n## Standing instructions\nBe concise.`),
      message('assistant', 'On it.')
    ];
    expect(visibleMessages(messages)).toHaveLength(2);
    expect(visibleMessages(messages).map(item => item.role)).toEqual(['user', 'assistant']);
    expect(messages).toHaveLength(3);
  });
});
