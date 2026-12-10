export type Route =
  | { name: 'chat'; conversationId: string | null }
  | { name: 'project'; folderId: string }
  | { name: 'connections' }
  | { name: 'settings'; section: string | null }
  | { name: 'scheduled'; taskId: string | null }
  | { name: 'space'; view: 'pages' | 'files'; pageId: string | null; assetId: string | null; conversationId: string | null }
  | { name: 'agents'; agentId: string | null }
  | { name: 'groups'; groupId: string | null }
  | { name: 'queue' }
  | { name: 'tasks' }
  | { name: 'login' }
  | { name: 'admin'; section: string | null };

function decodeSegment(raw: string): string {
  try {
    return decodeURIComponent(raw);
  } catch {
    return raw;
  }
}

export function parseHash(hash: string): Route {
  const value = hash.replace(/^#/, '');
  // Space M005: a section link carries a second fragment, as in
  // `#/space/pages/<id>#sec-<slug>`. The route is the path; the fragment
  // belongs to the surface that owns it and is read from the raw hash.
  const fragmentStart = value.indexOf('#');
  const withoutFragment = fragmentStart >= 0 ? value.slice(0, fragmentStart) : value;
  const path = withoutFragment.startsWith('/') ? withoutFragment : `/${withoutFragment}`;
  const queryStart = path.indexOf('?');
  const pathname = queryStart >= 0 ? path.slice(0, queryStart) : path;
  const search = queryStart >= 0 ? path.slice(queryStart + 1) : '';
  const parts = pathname.split('/').filter(Boolean);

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
  if (parts[0] === 'agents') {
    return { name: 'agents', agentId: parts[1] ? decodeSegment(parts[1]) : null };
  }
  if (parts[0] === 'groups') {
    return { name: 'groups', groupId: parts[1] ? decodeSegment(parts[1]) : null };
  }
  if (parts[0] === 'queue') return { name: 'queue' };
  // A014: the owner's work queue over the agent tree.
  if (parts[0] === 'tasks') return { name: 'tasks' };
  // H001: the sign-in screen lives outside the app shell.
  if (parts[0] === 'login') return { name: 'login' };
  // H003: routed administration tabs. Unknown sections fall back to Users in the console.
  if (parts[0] === 'admin') return { name: 'admin', section: parts[1] ? decodeSegment(parts[1]) : null };
  if (parts[0] === 'connections') return { name: 'connections' };
  if (parts[0] === 'space') {
    if (parts[1] === 'files') {
      const asset = new URLSearchParams(search).get('asset')?.trim() ?? '';
      return { name: 'space', view: 'files', pageId: null, assetId: asset || null, conversationId: null };
    }
    const chat = new URLSearchParams(search).get('chat')?.trim() ?? '';
    return {
      name: 'space',
      view: 'pages',
      pageId: parts[2] ? decodeSegment(parts[2]) : null,
      assetId: null,
      conversationId: chat || null
    };
  }
  if (parts[0] === 'library') {
    // Keep older coding and document links working; router.sync normalizes this
    // to the Space Files URL with replaceState so Back does not bounce.
    const asset = new URLSearchParams(search).get('asset')?.trim() ?? '';
    return { name: 'space', view: 'files', pageId: null, assetId: asset || null, conversationId: null };
  }
  if (parts[0] === 'settings') {
    // Tools M001: `#/settings/tools` opens the tool catalog. An unknown section
    // renders the ordinary Settings page, so an older link never strands.
    const section = parts[1] ? decodeSegment(parts[1]) : null;
    return { name: 'settings', section };
  }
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
  if (route.name === 'agents') return route.agentId ? `/agents/${encodeURIComponent(route.agentId)}` : '/agents';
  if (route.name === 'groups') return route.groupId ? `/groups/${encodeURIComponent(route.groupId)}` : '/groups';
  if (route.name === 'queue') return '/queue';
  if (route.name === 'tasks') return '/tasks';
  if (route.name === 'login') return '/login';
  if (route.name === 'admin') return route.section ? `/admin/${encodeURIComponent(route.section)}` : '/admin';
  if (route.name === 'project') return `/project/${encodeURIComponent(route.folderId)}`;
  if (route.name === 'connections') return '/connections';
  if (route.name === 'space') {
    if (route.view === 'files') {
      return route.assetId ? `/space/files?asset=${encodeURIComponent(route.assetId)}` : '/space/files';
    }
    const pagePath = route.pageId ? `/space/pages/${encodeURIComponent(route.pageId)}` : '/space/pages';
    return route.conversationId ? pagePath + '?chat=' + encodeURIComponent(route.conversationId) : pagePath;
  }
  if (route.name === 'settings') {
    return route.section ? `/settings/${encodeURIComponent(route.section)}` : '/settings';
  }
  if (route.name === 'scheduled') {
    return route.taskId ? `/scheduled/${encodeURIComponent(route.taskId)}` : '/scheduled';
  }
  if (route.conversationId) return `/chat/${encodeURIComponent(route.conversationId)}`;
  return '/chat';
}
