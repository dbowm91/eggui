import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';

vi.mock('../../space-api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../space-api')>();
  return {
    ...actual,
    refreshPage: vi.fn(),
    removePageRefreshSchedule: vi.fn(),
    schedulePageRefresh: vi.fn()
  };
});

import * as api from '../../space-api';
import { app } from '../../app-state.svelte';
import PageRefreshControls from './PageRefreshControls.svelte';
import type { PageDetail } from '../../space-api';

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  app.selectedConnectionId = '';
  app.selectedModelId = '';
  app.defaultModel = '';
  localStorage.clear();
});

const page: PageDetail = {
  id: 'page-1', parent_id: null, title: 'Living page', body_md: '', revision: 1,
  created_at_ms: 1, updated_at_ms: 1, archived_at_ms: null, auto_apply: false, last_refresh_at_ms: null, path: [], assets: []
};

describe('page refresh controls', () => {
  it('uses owner-facing copy for missing outcome and scheduled-task status', () => {
    const { container } = render(PageRefreshControls, { props: { page, onAutoApply: vi.fn().mockResolvedValue(true) } });
    expect(screen.getByText('Last outcome: No refresh outcome recorded.')).toBeTruthy();
    const note = container.querySelector('.page-refresh-note');
    expect(note?.textContent).toContain('Existing scheduled-task status is managed separately.');
    expect(note?.textContent).not.toMatch(/page API/i);
  });

  it('shows a server refusal and does not report the refresh as enqueued', async () => {
    app.selectedConnectionId = 'c-1';
    app.selectedModelId = 'm-1';
    vi.mocked(api.refreshPage).mockRejectedValue(new Error('Refresh refused: global refresh is disabled.'));
    render(PageRefreshControls, { props: { page, onAutoApply: vi.fn().mockResolvedValue(true) } });

    await fireEvent.click(screen.getByRole('button', { name: 'Refresh now' }));

    expect(api.refreshPage).toHaveBeenCalledWith(page.id, { connectionId: 'c-1', modelId: 'm-1' });
    expect(screen.getByRole('alert').textContent).toBe('Refresh refused: global refresh is disabled.');
    expect(screen.queryByText('Refresh enqueued.')).toBeNull();
  });

  it('refuses to refresh when no model is available', async () => {
    vi.mocked(api.refreshPage).mockResolvedValue({ status: 'enqueued', run_id: 'run-1' });
    render(PageRefreshControls, { props: { page, onAutoApply: vi.fn().mockResolvedValue(true) } });

    await fireEvent.click(screen.getByRole('button', { name: 'Refresh now' }));

    expect(api.refreshPage).not.toHaveBeenCalled();
    expect(screen.getByRole('alert').textContent).toBe('Choose a model before refreshing this page.');
  });

  it('falls back to the model the page last refreshed with', async () => {
    api.rememberPageRefreshModel('page-1', { connectionId: 'c-2', modelId: 'm-2' });
    vi.mocked(api.refreshPage).mockResolvedValue({ status: 'enqueued', run_id: 'run-1' });
    render(PageRefreshControls, { props: { page, onAutoApply: vi.fn().mockResolvedValue(true) } });

    await fireEvent.click(screen.getByRole('button', { name: 'Refresh now' }));

    expect(api.refreshPage).toHaveBeenCalledWith(page.id, { connectionId: 'c-2', modelId: 'm-2' });
  });

  it('says the global switch is off while it is off', () => {
    app.spaceRefreshEnabled = false;
    render(PageRefreshControls, { props: { page, onAutoApply: vi.fn().mockResolvedValue(true) } });

    expect(screen.getByText(/Scheduled refresh is off globally/)).toBeTruthy();
    expect(screen.getByText(/'Refresh now' works either way/)).toBeTruthy();
  });

  it('drops the global notice once the switch is on', () => {
    app.spaceRefreshEnabled = true;
    render(PageRefreshControls, { props: { page, onAutoApply: vi.fn().mockResolvedValue(true) } });

    expect(screen.queryByText(/Scheduled refresh is off globally/)).toBeNull();
  });
});
