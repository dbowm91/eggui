export type Route =
  | { name: 'chat'; conversationId: string | null }
  | { name: 'project'; folderId: string }
  | { name: 'connections' }
  | { name: 'settings' }
  | { name: 'scheduled'; taskId: string | null }
  | { name: 'library' };

export function parseHash(hash: string): Route {
  const value = hash.replace(/^#/, '');
  const path = value.startsWith('/') ? value : `/${value}`;
  const parts = path.split('/').filter(Boolean);

  if (parts.length === 0) return { name: 'chat', conversationId: null };
  if (parts[0] === 'chat') {
    const raw = parts[1];
    let conversationId: string | null = null;
    if (raw) {
      try {
        conversationId = decodeURIComponent(raw);
      } catch {
        conversationId = raw;
      }
    }
    return { name: 'chat', conversationId };
  }
  if (parts[0] === 'project') {
    const raw = parts[1];
    if (raw) {
      try {
        return { name: 'project', folderId: decodeURIComponent(raw) };
      } catch {
        return { name: 'project', folderId: raw };
      }
    }
    return { name: 'chat', conversationId: null };
  }
  if (parts[0] === 'connections') return { name: 'connections' };
  if (parts[0] === 'library') return { name: 'library' };
  if (parts[0] === 'settings') return { name: 'settings' };
  if (parts[0] === 'scheduled') {
    const raw = parts[1];
    if (!raw) return { name: 'scheduled', taskId: null };
    try {
      return { name: 'scheduled', taskId: decodeURIComponent(raw) };
    } catch {
      return { name: 'scheduled', taskId: raw };
    }
  }
  return { name: 'chat', conversationId: null };
}

export function routePath(route: Route): string {
  if (route.name === 'project') return `/project/${encodeURIComponent(route.folderId)}`;
  if (route.name === 'connections') return '/connections';
  if (route.name === 'library') return '/library';
  if (route.name === 'settings') return '/settings';
  if (route.name === 'scheduled') {
    return route.taskId ? `/scheduled/${encodeURIComponent(route.taskId)}` : '/scheduled';
  }
  if (route.conversationId) return `/chat/${encodeURIComponent(route.conversationId)}`;
  return '/chat';
}
