import { describe, expect, it, vi } from 'vitest';
import { app } from '../../app-state.svelte';
import type { CreatePageInput, Page } from '../../space-api';
import {
  createSaveAsPageAction,
  PAGE_MAX_TITLE_CHARS,
  pageRouteHref,
  saveAsPageBlocked,
  saveAsPageTitle
} from './save-as-page';

function page(overrides: Partial<Page> = {}): Page {
  return {
    id: 'created-page-id',
    parent_id: null,
    title: 'Saved response',
    body_md: 'Assistant response.',
    revision: 1,
    created_at_ms: 1,
    updated_at_ms: 1,
    archived_at_ms: null,
    auto_apply: false,
    last_refresh_at_ms: null,
    ...overrides
  };
}

describe('save as page', () => {
  it('save_as_page_summarizes_fences', async () => {
    const chartJson = JSON.stringify({
      version: 1,
      type: 'bar',
      title: 'Revenue by month',
      subtitle: 'Fixture data',
      x: { key: 'month', label: 'Month' },
      y: { key: 'revenue', label: 'Revenue', format: 'currency' },
      data: { values: [{ month: 'Jan', revenue: 120 }] }
    });
    const uiJson = [
      JSON.stringify({ version: '1.0', createSurface: { surfaceId: 's1', catalogId: 'eggui.native/1' } }),
      JSON.stringify({ version: '1.0', updateComponents: { surfaceId: 's1', components: [
        { id: 'root', component: 'Text', text: 'Private widget payload' }
      ] } })
    ].join('\n');
    const fence = String.fromCharCode(96).repeat(3);
    const content = [
      'Assistant summary.',
      fence + 'chart', chartJson, fence,
      fence + 'ui', uiJson, fence
    ].join('\n');
    const body = app.messageCopyText(content, []);
    const createPage = vi.fn(async (input: CreatePageInput) => page({ title: input.title, body_md: input.body_md ?? '' }));
    const save = createSaveAsPageAction(createPage);

    const result = await save({ body, conversationTitle: 'Chat title' });

    expect(result.status).toBe('created');
    expect(body).toContain('Revenue by month');
    expect(body).toContain('[interactive widget: 1 component]');
    expect(body).not.toContain(chartJson);
    expect(body).not.toContain(uiJson);
    expect(body).not.toContain('Private widget payload');
    expect(createPage).toHaveBeenCalledWith({ title: 'Chat title', body_md: body });
  });

  it('save_as_page_refuses_an_empty_body', async () => {
    const createPage = vi.fn(async (_input: CreatePageInput) => page());
    const save = createSaveAsPageAction(createPage);

    expect(await save({ body: '', conversationTitle: 'Chat title' })).toEqual({ status: 'empty' });
    expect(await save({ body: '  \n\t ', conversationTitle: 'Chat title' })).toEqual({ status: 'empty' });
    expect(createPage).not.toHaveBeenCalled();
  });

  it('truncates page titles to 160 Unicode characters', () => {
    const longTitle = '🙂'.repeat(PAGE_MAX_TITLE_CHARS + 1);
    const result = saveAsPageTitle(longTitle, 'fallback body');

    expect(result).toBe('🙂'.repeat(PAGE_MAX_TITLE_CHARS));
    expect(Array.from(result)).toHaveLength(PAGE_MAX_TITLE_CHARS);
  });

  it('falls back to the first body line when the conversation has no title', () => {
    expect(saveAsPageTitle(null, 'First body line\nSecond body line')).toBe('First body line');
  });

  it('keeps the original message and returns no notice result after a failed call', async () => {
    const originalBody = 'The assistant response remains unchanged.';
    const failure = new Error('Page service unavailable');
    const createPage = vi.fn(async (_input: CreatePageInput) => { throw failure; });
    const save = createSaveAsPageAction(createPage);

    const result = await save({ body: originalBody, conversationTitle: 'Chat title' });

    expect(result).toEqual({ status: 'failed', error: failure });
    expect(result).not.toHaveProperty('page');
    expect(originalBody).toBe('The assistant response remains unchanged.');
    expect(createPage).toHaveBeenCalledWith({ title: 'Chat title', body_md: originalBody });
  });

  it('posts once when invoked twice while the first create is pending', async () => {
    let resolveCreate!: (created: Page) => void;
    const createPage = vi.fn((_input: CreatePageInput) => new Promise<Page>(resolve => { resolveCreate = resolve; }));
    const pendingChanges: boolean[] = [];
    const save = createSaveAsPageAction(createPage, pending => pendingChanges.push(pending));

    const first = save({ body: 'One answer.', conversationTitle: 'Chat title' });
    expect(createPage).toHaveBeenCalledTimes(1);
    expect(await save({ body: 'One answer.', conversationTitle: 'Chat title' })).toEqual({ status: 'pending' });
    expect(createPage).toHaveBeenCalledTimes(1);

    const created = page();
    resolveCreate(created);
    expect(await first).toEqual({ status: 'created', page: created });
    expect(pendingChanges).toEqual([true, false]);
  });

  it('blocks the action while a create is pending or the page tree is loading', () => {
    expect(saveAsPageBlocked(false, false)).toBe(false);
    expect(saveAsPageBlocked(true, false)).toBe(true);
    expect(saveAsPageBlocked(false, true)).toBe(true);
    expect(saveAsPageBlocked(true, true)).toBe(true);
  });

  it('builds the success link from the created page id', async () => {
    const created = page({ id: 'server-created-page-id' });
    const save = createSaveAsPageAction(vi.fn(async (_input: CreatePageInput) => created));
    const result = await save({ body: 'One answer.', conversationTitle: 'Chat title' });

    expect(result.status).toBe('created');
    if (result.status !== 'created') throw new Error('Expected a created page.');
    const href = pageRouteHref(result.page.id);
    expect(href).toBe('#/space/pages/server-created-page-id');
    expect(decodeURIComponent(href.slice('#/space/pages/'.length))).toBe(created.id);
  });
});
