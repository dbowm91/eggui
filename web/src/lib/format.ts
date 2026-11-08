import type { Conversation } from './api';

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)} KiB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MiB`;
}

export function formatDuration(milliseconds: number): string {
  const totalSeconds = Math.max(0, Math.round(milliseconds / 1000));
  if (totalSeconds === 0) return '<1s';
  if (totalSeconds < 60) return `${totalSeconds}s`;
  const minutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  if (minutes < 60) return seconds ? `${minutes}m ${seconds}s` : `${minutes}m`;
  const hours = Math.floor(minutes / 60);
  const remainingMinutes = minutes % 60;
  return remainingMinutes ? `${hours}h ${remainingMinutes}m` : `${hours}h`;
}

export function formatAbsoluteTimestamp(timestamp: number): string {
  return new Date(timestamp).toLocaleString(undefined, { year: 'numeric', month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit' });
}

export function sameCalendarDay(first: number, second: number): boolean {
  const a = new Date(first);
  const b = new Date(second);
  return a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate();
}

export function formatDayDivider(timestamp: number, now = Date.now()): string {
  const date = new Date(timestamp);
  const today = new Date(now);
  const startOfToday = new Date(today.getFullYear(), today.getMonth(), today.getDate()).getTime();
  const startOfDate = new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
  const dayLabel = startOfDate === startOfToday
    ? 'Today'
    : startOfDate === startOfToday - 86_400_000
      ? 'Yesterday'
      : date.toLocaleDateString(undefined, { month: 'long', day: 'numeric', year: date.getFullYear() === today.getFullYear() ? undefined : 'numeric' });
  const timeLabel = date.toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' });
  return `${dayLabel} · ${timeLabel}`;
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
