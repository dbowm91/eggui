import { describe, expect, it, vi } from 'vitest';
import { parseHash, routePath } from './routes';
import { router } from './router.svelte';
import { settingsTabs } from './settings-tabs';

describe('hash router', () => {
  it('normalizes the root and unknown routes to empty chat', () => {
    expect(parseHash('')).toEqual({ name: 'chat', conversationId: null });
    expect(parseHash('#/')).toEqual({ name: 'chat', conversationId: null });
    expect(parseHash('#/unknown')).toEqual({ name: 'chat', conversationId: null });
  });

  it('keeps a section fragment out of the route and reads the page id', () => {
    // A copied section link is `#/space/pages/<id>#sec-<slug>`.
    expect(parseHash('#/space/pages/page-42#sec-alpha-1')).toEqual({
      name: 'space', view: 'pages', pageId: 'page-42', assetId: null, conversationId: null
    });
    expect(parseHash('#/space/pages/page-42?chat=chat-7#sec-alpha-1')).toEqual({
      name: 'space', view: 'pages', pageId: 'page-42', assetId: null, conversationId: 'chat-7'
    });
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

  it('round-trips work-item review deep links', () => {
    expect(parseHash('#/tasks')).toEqual({ name: 'tasks', groupId: null, state: null, itemId: null });
    const route = { name: 'tasks' as const, groupId: 'group-1', state: 'review', itemId: 'item-1' };
    expect(routePath(route)).toBe('/tasks?group=group-1&state=review&item=item-1');
    expect(parseHash(`#${routePath(route)}`)).toEqual(route);
  });

  it('the_library_url_redirects_to_the_files_view_and_keeps_the_asset', () => {
    const files = { name: 'space' as const, view: 'files' as const, pageId: null, assetId: 'x', conversationId: null };
    expect(parseHash('#/library?asset=x')).toEqual(files);
    expect(parseHash('#/library?asset=a%20b')).toEqual({ ...files, assetId: 'a b' });
    expect(parseHash('#/library?asset=')).toEqual({ ...files, assetId: null });
    expect(parseHash('#/library?other=1')).toEqual({ ...files, assetId: null });
    expect(routePath(files)).toBe('/space/files?asset=x');
  });

  it('round-trips every Space route and the page chat query', () => {
    const routes = [
      { name: 'space', view: 'pages', pageId: null, assetId: null, conversationId: null },
      { name: 'space', view: 'pages', pageId: 'page-1', assetId: null, conversationId: null },
      { name: 'space', view: 'pages', pageId: 'a b/c', assetId: null, conversationId: null },
      { name: 'space', view: 'pages', pageId: 'page-1', assetId: null, conversationId: 'chat id/1' },
      { name: 'space', view: 'files', pageId: null, assetId: null, conversationId: null },
      { name: 'space', view: 'files', pageId: null, assetId: 'x', conversationId: null },
      { name: 'space', view: 'files', pageId: null, assetId: 'a b/c', conversationId: null }
    ] as const;
    for (const route of routes) expect(parseHash(`#${routePath(route)}`)).toEqual(route);
    expect(parseHash('#/space/pages/page-1?chat=chat-1')).toEqual({
      name: 'space', view: 'pages', pageId: 'page-1', assetId: null, conversationId: 'chat-1'
    });
    expect(parseHash('#/space/files?asset=x')).toEqual({
      name: 'space', view: 'files', pageId: null, assetId: 'x', conversationId: null
    });
    expect(routePath(routes[0])).toBe('/space/pages');
    expect(routePath(routes[1])).toBe('/space/pages/page-1');
    expect(routePath(routes[3])).toBe('/space/pages/page-1?chat=chat%20id%2F1');
    expect(routePath(routes[4])).toBe('/space/files');
  });

  it('rewrites the legacy Library hash without a Back-button bounce', async () => {
    router.dispose();
    window.history.replaceState(null, '', '#/space/pages');
    router.init();
    const replace = vi.spyOn(window.history, 'replaceState');
    try {
      const changed = new Promise<void>(resolve => window.addEventListener('hashchange', () => resolve(), { once: true }));
      router.navigate('/library?asset=x');
      await changed;
      expect(router.route).toEqual({ name: 'space', view: 'files', pageId: null, assetId: 'x', conversationId: null });
      expect(window.location.hash).toBe('#/space/files?asset=x');
      expect(replace).toHaveBeenCalledTimes(1);

      const returned = new Promise<void>(resolve => {
        const check = () => { if (window.location.hash === '#/space/pages') resolve(); };
        window.addEventListener('popstate', check);
        window.addEventListener('hashchange', check);
      });
      window.history.back();
      await returned;
      expect(window.location.hash).toBe('#/space/pages');
      expect(router.route).toEqual({ name: 'space', view: 'pages', pageId: null, assetId: null, conversationId: null });
    } finally {
      replace.mockRestore();
      router.dispose();
      window.history.replaceState(null, '', '#/chat');
    }
  });
});
