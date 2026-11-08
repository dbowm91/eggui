import { afterEach, describe, expect, it, vi } from 'vitest';
import type { GenerationEvent } from './api';
import {
  appendIncognitoMessage,
  applyIncognitoEvent,
  buildIncognitoAssistantMessage,
  createIncognitoMessage,
  emptyIncognitoLive,
  incognitoExpiryLabel,
  incognitoHttpMessage,
  incognitoMessageStatusLabel,
  incognitoSessionEndedNotice,
  reduceIncognitoEvents
} from './incognito';

function event(sequence: number, kind: GenerationEvent['event']): GenerationEvent {
  return { version: 1, run_id: 'run-1', sequence, event: kind };
}

afterEach(() => vi.unstubAllGlobals());

describe('incognito event aggregation', () => {
  it('accumulates text, reasoning and usage', () => {
    let live = emptyIncognitoLive();
    live = applyIncognitoEvent(live, event(1, { type: 'text_delta', text: 'Hello' }));
    live = applyIncognitoEvent(live, event(2, { type: 'reasoning_delta', text: 'Think' }));
    live = applyIncognitoEvent(live, event(3, { type: 'usage', input_tokens: 5, output_tokens: 2 }));
    live = applyIncognitoEvent(live, event(4, { type: 'text_delta', text: ' world' }));

    expect(live.text).toBe('Hello world');
    expect(live.reasoning).toBe('Think');
    expect(live.usage).toEqual({ input: 5, output: 2 });
    expect(live.lastSequence).toBe(4);
    expect(live.status).toBe('streaming');
  });

  it('ignores replayed or duplicate sequences', () => {
    let live = emptyIncognitoLive();
    live = applyIncognitoEvent(live, event(1, { type: 'text_delta', text: 'once' }));
    live = applyIncognitoEvent(live, event(1, { type: 'text_delta', text: ' again' }));
    expect(live.text).toBe('once');
    expect(live.lastSequence).toBe(1);
  });

  it('marks terminal states and preserves partial text', () => {
    let live = emptyIncognitoLive();
    live = applyIncognitoEvent(live, event(1, { type: 'text_delta', text: 'partial answer' }));
    live = applyIncognitoEvent(live, event(2, { type: 'cancelled' }));
    expect(live.status).toBe('cancelled');
    expect(live.text).toBe('partial answer');

    live = applyIncognitoEvent(live, event(3, { type: 'failed', code: 'provider_error', message: 'Provider failed.' }));
    expect(live.status).toBe('failed');
    expect(live.error).toBe('Provider failed.');
    expect(live.text).toBe('partial answer');
  });

  it('reduces a batch in sequence order', () => {
    const live = reduceIncognitoEvents(emptyIncognitoLive(), [
      event(1, { type: 'reasoning_delta', text: 'Plan. ' }),
      event(2, { type: 'text_delta', text: 'Answer' }),
      event(3, { type: 'usage', input_tokens: 10, output_tokens: 4 }),
      event(4, { type: 'completed', finish_reason: 'stop' })
    ]);
    expect(live.text).toBe('Answer');
    expect(live.reasoning).toBe('Plan. ');
    expect(live.usage).toEqual({ input: 10, output: 4 });
    expect(live.status).toBe('completed');
  });
});

describe('incognito message assembly', () => {
  it('creates user and assistant messages without session identifiers', () => {
    const user = createIncognitoMessage('user', 'hello', 100, 1);
    const live = { ...emptyIncognitoLive(), text: 'partial answer', status: 'cancelled' as const };
    const assistant = buildIncognitoAssistantMessage(live, 2, 200);

    expect(user).toEqual({ id: 'incognito-message-1', role: 'user', text: 'hello', created_at_ms: 100 });
    expect(assistant).toEqual({
      id: 'incognito-message-2',
      role: 'assistant',
      text: 'partial answer',
      created_at_ms: 200,
      status: 'cancelled'
    });
    expect(JSON.stringify([user, assistant])).not.toContain('session');
  });

  it('does not append a message for an empty or still-streaming response', () => {
    expect(buildIncognitoAssistantMessage({ ...emptyIncognitoLive(), status: 'streaming', text: 'partial' }, 1, 1)).toBeNull();
    expect(buildIncognitoAssistantMessage({ ...emptyIncognitoLive(), status: 'completed' }, 1, 1)).toBeNull();
  });

  it('appends messages immutably', () => {
    const first = createIncognitoMessage('user', 'one', 1, 1);
    const second = createIncognitoMessage('assistant', 'two', 2, 2);
    const original = [first];
    const next = appendIncognitoMessage(original, second);
    expect(original).toEqual([first]);
    expect(next).toEqual([first, second]);
  });

  it('labels non-complete statuses for assistive output', () => {
    expect(incognitoMessageStatusLabel('cancelled')).toBe('Response stopped');
    expect(incognitoMessageStatusLabel('failed')).toBe('Response failed');
    expect(incognitoMessageStatusLabel('interrupted')).toBe('Response interrupted');
  });
});

describe('incognito error and expiry copy', () => {
  it('maps expiry and limit statuses to clear messages', () => {
    expect(incognitoHttpMessage(404)).toBe(incognitoSessionEndedNotice);
    expect(incognitoHttpMessage(409)).toContain('already running');
    expect(incognitoHttpMessage(413)).toContain('1 MiB');
    expect(incognitoHttpMessage(429, 'Close an incognito chat before starting another.'))
      .toBe('Close an incognito chat before starting another.');
    expect(incognitoHttpMessage(429)).toContain('limit');
    expect(incognitoHttpMessage(400, 'Enter a non-empty incognito prompt.')).toBe('Enter a non-empty incognito prompt.');
    expect(incognitoHttpMessage(0)).toContain('could not reach the local server');
  });

  it('formats session expiry without a recovery hint', () => {
    expect(incognitoExpiryLabel(0, 0)).toBe('');
    expect(incognitoExpiryLabel(60_000, 0)).toBe('Expires in 1 min');
    expect(incognitoExpiryLabel(60_000, 59_500)).toBe('Expires in under a minute');
    expect(incognitoExpiryLabel(1, 2)).toBe('Session expired');
  });
});

describe('incognito persistence boundary', () => {
  it('never reads or writes browser storage while aggregating or assembling messages', () => {
    const storage = {
      getItem: vi.fn(() => { throw new Error('storage read is forbidden for incognito'); }),
      setItem: vi.fn(() => { throw new Error('storage write is forbidden for incognito'); }),
      removeItem: vi.fn(() => { throw new Error('storage removal is forbidden for incognito'); }),
      clear: vi.fn(() => { throw new Error('storage clear is forbidden for incognito'); }),
      key: vi.fn(() => { throw new Error('storage key access is forbidden for incognito'); }),
      length: 0
    };
    const indexed = {
      open: vi.fn(() => { throw new Error('IndexedDB is forbidden for incognito'); })
    };
    vi.stubGlobal('localStorage', storage);
    vi.stubGlobal('sessionStorage', storage);
    vi.stubGlobal('indexedDB', indexed);

    let live = emptyIncognitoLive();
    live = reduceIncognitoEvents(live, [
      event(1, { type: 'text_delta', text: 'kept in memory' }),
      event(2, { type: 'completed', finish_reason: 'stop' })
    ]);
    const messages = appendIncognitoMessage(
      appendIncognitoMessage([], createIncognitoMessage('user', 'prompt', 1, 1)),
      buildIncognitoAssistantMessage(live, 2, 2)!
    );

    expect(messages).toHaveLength(2);
    expect(storage.getItem).not.toHaveBeenCalled();
    expect(storage.setItem).not.toHaveBeenCalled();
    expect(storage.removeItem).not.toHaveBeenCalled();
    expect(storage.clear).not.toHaveBeenCalled();
    expect(storage.key).not.toHaveBeenCalled();
    expect(indexed.open).not.toHaveBeenCalled();
  });
});
