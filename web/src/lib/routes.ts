export type Route =
  | { name: 'chat'; conversationId: string | null }
  | { name: 'incognito' }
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
  if (parts[0] === 'connections') return { name: 'connections' };
  if (parts[0] === 'settings') return { name: 'settings' };
  if (parts[0] === 'incognito') return { name: 'incognito' };
  return { name: 'chat', conversationId: null };
}

export function routePath(route: Route): string {
  if (route.name === 'connections') return '/connections';
  if (route.name === 'settings') return '/settings';
  if (route.name === 'incognito') return '/incognito';
  if (route.conversationId) return `/chat/${encodeURIComponent(route.conversationId)}`;
  return '/chat';
}
