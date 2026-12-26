import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import SettingsPage from './SettingsPage.svelte';
import { app } from '../../app-state.svelte';
import { router } from '../../router.svelte';
import type { PortableBundle } from '../../api';

const bundle = { conversations: [] } as unknown as PortableBundle;

beforeEach(() => {
  router.route = { name: 'settings', section: 'data' };
  app.importFile = null;
  app.importBundleDraft = null;
  app.importMode = 'merge';
  app.importPreviewMode = null;
  app.importPreview = '';
  app.importing = false;
  vi.spyOn(app, 'loadAttachmentStorage').mockResolvedValue();
});

afterEach(() => {
  cleanup();
  router.route = { name: 'chat', conversationId: null };
  app.importFile = null;
  app.importBundleDraft = null;
  app.importMode = 'merge';
  app.importPreviewMode = null;
  app.importPreview = '';
  app.importing = false;
  vi.restoreAllMocks();
});

describe('Settings import controls (C5-W6)', () => {
  it('disables the import mode select and buttons while importing', async () => {
    app.importFile = { name: 'archive.json', size: 100 } as File;
    app.importBundleDraft = bundle;
    app.importPreviewMode = 'merge';
    app.importing = true;
    render(SettingsPage);
    const select = await screen.findByLabelText('Import mode') as HTMLSelectElement;
    expect(select.disabled).toBe(true);
    expect((screen.getByRole('button', { name: 'Validate import' }) as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByRole('button', { name: 'Importing…' }) as HTMLButtonElement).disabled).toBe(true);

    app.importing = false;
    await waitFor(() => expect(select.disabled).toBe(false));
  });

  it('changing the mode invalidates the validated draft and its apply action', async () => {
    app.importFile = { name: 'archive.json', size: 100 } as File;
    app.importBundleDraft = bundle;
    app.importPreviewMode = 'merge';
    app.importPreview = '1 conversations ready';
    render(SettingsPage);
    const select = await screen.findByLabelText('Import mode') as HTMLSelectElement;
    expect(screen.getByRole('button', { name: 'Apply merge import' })).toBeTruthy();
    expect(screen.getByText('1 conversations ready')).toBeTruthy();

    await fireEvent.change(select, { target: { value: 'replace' } });
    expect(app.importMode).toBe('replace');
    expect(app.importBundleDraft).toBeNull();
    expect(app.importPreview).toBe('');
    expect(screen.queryByRole('button', { name: 'Review and replace' })).toBeNull();
  });
});
