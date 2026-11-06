import { describe, expect, it } from 'vitest';
import { groupConversations } from './format';
import type { Conversation } from './api';

function conversation(id: string, pinned = false, updated = Date.now()): Conversation {
  return {
    id,
    title: id,
    created_at_ms: updated,
    updated_at_ms: updated,
    selected_branch_id: 'branch',
    archived: false,
    pinned,
    folder_id: null,
    folder_name: null
  };
}

describe('conversation grouping', () => {
  it('keeps pinned conversations out of date groups', () => {
    const groups = groupConversations([conversation('pinned', true), conversation('recent')]);
    expect(groups.map(group => group.label)).toEqual(['Today']);
    expect(groups.reduce<string[]>((ids, group) => ids.concat(group.items.map(item => item.id)), [])).toEqual(['recent']);
  });

  it('orders date groups from newest to oldest', () => {
    const now = Date.now();
    const groups = groupConversations([
      conversation('older', false, now - 10 * 86_400_000),
      conversation('today', false, now),
      conversation('yesterday', false, now - 86_400_000)
    ]);
    expect(groups.map(group => group.label)).toEqual(['Today', 'Yesterday', 'Older']);
  });
});
