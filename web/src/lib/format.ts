import type { Conversation } from './api';

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)} KiB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MiB`;
}

export function formatRelativeTime(timestamp: number): string {
  const delta = Date.now() - timestamp;
  const minutes = Math.floor(delta / 60_000);
  if (minutes < 1) return 'just now';
  if (minutes < 60) return `${minutes}m ago`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours}h ago`;
  const days = Math.floor(hours / 24);
  if (days < 7) return `${days}d ago`;
  return new Date(timestamp).toLocaleDateString(undefined, { month: 'short', day: 'numeric' });
}

export function dayBucket(timestamp: number): 'Today' | 'Yesterday' | 'Previous 7 days' | 'Older' {
  const now = new Date();
  const date = new Date(timestamp);
  const startOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  if (timestamp >= startOfToday) return 'Today';
  if (timestamp >= startOfToday - 86_400_000) return 'Yesterday';
  if (timestamp >= startOfToday - 6 * 86_400_000) return 'Previous 7 days';
  return 'Older';
}

export type ConversationGroup = {
  label: string;
  items: Conversation[];
};

export function groupConversations(items: Conversation[]): ConversationGroup[] {
  const order = ['Today', 'Yesterday', 'Previous 7 days', 'Older'];
  const map = new Map<string, Conversation[]>();
  for (const item of items) {
    if (item.pinned) continue;
    const label = dayBucket(item.updated_at_ms);
    const group = map.get(label) ?? [];
    group.push(item);
    map.set(label, group);
  }
  return order
    .filter(label => map.has(label))
    .map(label => ({ label, items: map.get(label)! }));
}
