export type Route =
  | { name: 'chat'; conversationId: string | null }
  | { name: 'project'; folderId: string }
  | { name: 'connections' }
  | { name: 'settings'; section: string | null }
  | { name: 'scheduled'; taskId: string | null }
  | { name: 'library'; assetId: string | null }
  | { name: 'agents'; agentId: string | null }
  | { name: 'groups'; groupId: string | null }
  | { name: 'queue' };

function decodeSegment(raw: string): string {
  try {
    return decodeURIComponent(raw);
  } catch {
    return raw;
  }
}

export function parseHash(hash: string): Route {
  const value = hash.replace(/^#/, '');
  const path = value.startsWith('/') ? value : `/${value}`;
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
  if (parts[0] === 'connections') return { name: 'connections' };
  if (parts[0] === 'library') {
    // Coding M004: `#/library?asset=<library_asset_id>` focuses one saved file.
    const asset = new URLSearchParams(search).get('asset')?.trim() ?? '';
    return { name: 'library', assetId: asset || null };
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
  if (route.name === 'project') return `/project/${encodeURIComponent(route.folderId)}`;
  if (route.name === 'connections') return '/connections';
  if (route.name === 'library') {
    return route.assetId ? `/library?asset=${encodeURIComponent(route.assetId)}` : '/library';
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
