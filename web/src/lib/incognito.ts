import type { GenerationEvent } from './api';

/**
 * Incognito is a local-retention boundary, not anonymity. Everything in this
 * module is in-memory only: it must never read or write browser storage.
 */
export const incognitoBanner =
  'Not saved locally · not searchable or exportable · the provider still receives this content · memory, tools, attachments and deep research are off.';

export const incognitoEmptyExplanation =
  'Incognito is a local-retention boundary, not anonymity. EggUI does not save this chat, but the model provider you selected still receives every message.';

export const incognitoLimitationNote =
  'Text only. No memory, project instructions, tools, attachments, web search, deep research, drafts, export, or history entry.';

export const incognitoSessionEndedNotice = 'Incognito session ended. Nothing was saved.';

export const incognitoPromptLimitMessage = 'Incognito prompts are limited to 1 MiB.';

export type IncognitoRole = 'user' | 'assistant';
export type IncognitoMessageStatus = 'complete' | 'cancelled' | 'failed' | 'interrupted';
export type IncognitoRunStatus = 'idle' | 'streaming' | 'completed' | 'cancelled' | 'failed' | 'interrupted';

export type IncognitoMessage = {
  id: string;
  role: IncognitoRole;
  text: string;
  created_at_ms: number;
  status?: IncognitoMessageStatus;
};

export type IncognitoUsage = {
  input: number | null;
  output: number | null;
};

export type IncognitoLiveState = {
  text: string;
  reasoning: string;
  status: IncognitoRunStatus;
  error: string;
  lastSequence: number;
  usage: IncognitoUsage;
};

export function emptyIncognitoLive(): IncognitoLiveState {
  return {
    text: '',
    reasoning: '',
    status: 'idle',
    error: '',
    lastSequence: 0,
    usage: { input: null, output: null }
  };
}

/**
 * Applies one provider event to an in-memory live response. Duplicate or
 * replayed sequences are ignored so reconnect attempts cannot duplicate text.
 */
export function applyIncognitoEvent(state: IncognitoLiveState, event: GenerationEvent): IncognitoLiveState {
  if (event.sequence <= state.lastSequence) return state;
  const next: IncognitoLiveState = {
    ...state,
    lastSequence: event.sequence,
    usage: { ...state.usage }
  };
  switch (event.event.type) {
    case 'text_delta':
      next.text = state.text + event.event.text;
      next.status = 'streaming';
      break;
    case 'reasoning_delta':
      next.reasoning = state.reasoning + event.event.text;
      next.status = 'streaming';
      break;
    case 'usage':
      next.usage = { input: event.event.input_tokens, output: event.event.output_tokens };
      break;
    case 'completed':
      next.status = 'completed';
      break;
    case 'cancelled':
      next.status = 'cancelled';
      break;
    case 'failed':
      next.status = 'failed';
      next.error = event.event.message;
      break;
    case 'interrupted':
      next.status = 'interrupted';
      break;
    case 'tool_calls_ready':
    case 'tool_activity':
      break;
  }
  return next;
}

export function reduceIncognitoEvents(state: IncognitoLiveState, events: GenerationEvent[]): IncognitoLiveState {
  return events.reduce(applyIncognitoEvent, state);
}

export function createIncognitoMessage(
  role: IncognitoRole,
  text: string,
  createdAtMs: number,
  sequence: number
): IncognitoMessage {
  return {
    id: `incognito-message-${sequence}`,
    role,
    text,
    created_at_ms: createdAtMs
  };
}

export function appendIncognitoMessage(messages: IncognitoMessage[], message: IncognitoMessage): IncognitoMessage[] {
  return [...messages, message];
}

export function incognitoRunStatusToMessageStatus(status: IncognitoRunStatus): IncognitoMessageStatus | null {
  if (status === 'completed') return 'complete';
  if (status === 'cancelled' || status === 'failed' || status === 'interrupted') return status;
  return null;
}

/**
 * Terminal live text becomes an in-memory transcript message. Failed,
 * cancelled and interrupted runs keep the partial text that was already shown.
 */
export function buildIncognitoAssistantMessage(
  live: IncognitoLiveState,
  sequence: number,
  createdAtMs: number
): IncognitoMessage | null {
  const status = incognitoRunStatusToMessageStatus(live.status);
  if (!status || !live.text.trim()) return null;
  return {
    ...createIncognitoMessage('assistant', live.text, createdAtMs, sequence),
    status
  };
}

export function incognitoMessageStatusLabel(status: IncognitoMessageStatus): string {
  if (status === 'complete') return 'Complete';
  if (status === 'cancelled') return 'Response stopped';
  if (status === 'failed') return 'Response failed';
  return 'Response interrupted';
}

export function incognitoHttpMessage(status: number, serverMessage = ''): string {
  if (status === 404) return incognitoSessionEndedNotice;
  if (status === 409) return 'An incognito response is already running. Wait for it to finish or stop it first.';
  if (status === 413) return incognitoPromptLimitMessage;
  if (status === 429) return serverMessage || 'Incognito is at its session or run limit. Close an incognito chat and try again.';
  if (status === 400) return serverMessage || 'The incognito prompt or model was rejected. Check the model and try again.';
  if (!status) return 'Incognito could not reach the local server. Nothing was saved.';
  return serverMessage || 'Incognito request failed.';
}

export function incognitoExpiryLabel(expiresAtMs: number, nowMs: number): string {
  if (!expiresAtMs) return '';
  const remaining = expiresAtMs - nowMs;
  if (remaining <= 0) return 'Session expired';
  if (remaining < 60_000) return 'Expires in under a minute';
  return `Expires in ${Math.ceil(remaining / 60_000)} min`;
}
