// A bot wake brief is server-authored context, not a turn the owner wrote.
//
// The server stores the brief as the `user` message of a bot wake so the
// model reads it as its instructions. It is long and repetitive, so the chat
// never shows it: it would fill the transcript and push the owner's own turns
// off screen. The marker is the first line of every brief, and it is the one
// predicate the server uses as well.

import type { Message } from './api';

/** The marker the server puts on the first line of every bot wake brief. */
export const WAKE_BRIEF_MARKER = '[bot-wake-brief]';

/** The stored text of a message, joined across its parts. */
export function messageText(contentJson: string): string {
  try {
    const parts = JSON.parse(contentJson) as Array<{ text?: string }>;
    return parts.map(part => part.text ?? '').join('');
  } catch {
    return '';
  }
}

/** True when a stored message is a server-authored bot wake brief. */
export function isWakeBrief(message: Message): boolean {
  if (message.role !== 'user') return false;
  return messageText(message.content_json).trimStart().startsWith(WAKE_BRIEF_MARKER);
}

/** The messages the chat shows: the transcript without the bot wake briefs. */
export function visibleMessages(messages: Message[]): Message[] {
  return messages.filter(message => !isWakeBrief(message));
}
