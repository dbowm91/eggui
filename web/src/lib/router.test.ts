import { describe, expect, it } from 'vitest';
import { parseHash, routePath } from './routes';
import { settingsTabs } from './settings-tabs';

describe('hash router', () => {
  it('normalizes the root and unknown routes to empty chat', () => {
    expect(parseHash('')).toEqual({ name: 'chat', conversationId: null });
    expect(parseHash('#/')).toEqual({ name: 'chat', conversationId: null });
    expect(parseHash('#/unknown')).toEqual({ name: 'chat', conversationId: null });
  });

  it('parses chat, connections, and settings routes', () => {
    expect(parseHash('#/chat/abc-123')).toEqual({ name: 'chat', conversationId: 'abc-123' });
    expect(parseHash('#/connections')).toEqual({ name: 'connections' });
    expect(parseHash('#/settings')).toEqual({ name: 'settings', section: null });
    expect(parseHash('#/settings/tools')).toEqual({ name: 'settings', section: 'tools' });
    expect(parseHash('#/settings/memory')).toEqual({ name: 'settings', section: 'memory' });
    expect(parseHash('#/settings/data')).toEqual({ name: 'settings', section: 'data' });
    expect(parseHash('#/settings/unknown')).toEqual({ name: 'settings', section: 'unknown' });
  });

  it('round-trips all seven Settings tabs through the path helper', () => {
    const routes = settingsTabs.map(({ id }) => ({
      name: 'settings' as const,
      section: id === 'general' ? null : id
    }));
    expect(routes.map(routePath)).toEqual([
      '/settings',
      '/settings/search',
      '/settings/tools',
      '/settings/memory',
      '/settings/bots',
      '/settings/coding',
      '/settings/data'
    ]);
    for (const route of routes) expect(parseHash(`#${routePath(route)}`)).toEqual(route);
  });

  it('round-trips conversation ids through the path helper', () => {
    const route = { name: 'chat' as const, conversationId: 'a b/c' };
    expect(parseHash(`#${routePath(route)}`)).toEqual(route);
    expect(routePath({ name: 'chat', conversationId: null })).toBe('/chat');
  });

  it('parses and round-trips scheduled routes', () => {
    expect(parseHash('#/scheduled')).toEqual({ name: 'scheduled', taskId: null });
    expect(parseHash('#/scheduled/task-1')).toEqual({ name: 'scheduled', taskId: 'task-1' });
    expect(parseHash('#/scheduled/a%20b')).toEqual({ name: 'scheduled', taskId: 'a b' });
    expect(routePath({ name: 'scheduled', taskId: null })).toBe('/scheduled');
    const route = { name: 'scheduled' as const, taskId: 'a b/c' };
    expect(routePath(route)).toBe('/scheduled/a%20b%2Fc');
    expect(parseHash(`#${routePath(route)}`)).toEqual(route);
    expect(parseHash('#/scheduled/')).toEqual({ name: 'scheduled', taskId: null });
  });

  it('parses and round-trips project home routes', () => {
    expect(parseHash('#/project/folder-1')).toEqual({ name: 'project', folderId: 'folder-1' });
    expect(parseHash('#/project/a%20b')).toEqual({ name: 'project', folderId: 'a b' });
    expect(parseHash('#/project')).toEqual({ name: 'chat', conversationId: null });
    const route = { name: 'project' as const, folderId: 'a b/c' };
    expect(routePath(route)).toBe('/project/a%20b%2Fc');
    expect(parseHash(`#${routePath(route)}`)).toEqual(route);
  });

  it('parses the Library route and round-trips it', () => {
    expect(parseHash('#/library')).toEqual({ name: 'library', assetId: null });
    expect(routePath({ name: 'library', assetId: null })).toBe('/library');
  });

  it('carries the Library asset focus query', () => {
    expect(parseHash('#/library?asset=lib_1')).toEqual({ name: 'library', assetId: 'lib_1' });
    expect(parseHash('#/library?asset=a%20b')).toEqual({ name: 'library', assetId: 'a b' });
    expect(parseHash('#/library?asset=')).toEqual({ name: 'library', assetId: null });
    expect(parseHash('#/library?other=1')).toEqual({ name: 'library', assetId: null });
    const route = { name: 'library' as const, assetId: 'a b/c' };
    expect(routePath(route)).toBe('/library?asset=a%20b%2Fc');
    expect(parseHash(`#${routePath(route)}`)).toEqual(route);
  });
});
