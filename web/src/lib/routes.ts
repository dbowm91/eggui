export type Route =
  | { name: 'chat'; conversationId: string | null }
  | { name: 'project'; folderId: string }
  | { name: 'connections' }
  | { name: 'settings' };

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
  if (parts[0] === 'settings') return { name: 'settings' };
  return { name: 'chat', conversationId: null };
}

export function routePath(route: Route): string {
  if (route.name === 'project') return `/project/${encodeURIComponent(route.folderId)}`;
  if (route.name === 'connections') return '/connections';
  if (route.name === 'settings') return '/settings';
  if (route.conversationId) return `/chat/${encodeURIComponent(route.conversationId)}`;
  return '/chat';
}
