import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, waitFor } from '@testing-library/svelte';

vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return {
    ...actual,
    updateAppSettings: vi.fn(),
    resetBrowserProfile: vi.fn()
  };
});

vi.mock('../../confirm.svelte', () => ({
  confirmDialog: { ask: vi.fn(async () => true) }
}));

import * as api from '../../api';
import type { AppSettings } from '../../api';
import { app } from '../../app-state.svelte';
import { confirmDialog } from '../../confirm.svelte';
import BrowserSettings from './BrowserSettings.svelte';

afterEach(() => cleanup());

function settings(overrides: Partial<AppSettings> = {}): AppSettings {
  return {
    web_search_enabled: true,
    memory_enabled: true,
    memory_auto_capture: true,
    memory_sensitive_auto_capture: false,
    web_search_max_tier: 'auto',
    web_search_standard_deadline_seconds: 180,
    web_search_thorough_deadline_seconds: 600,
    deep_research_deadline_seconds: 1200,
    web_search_subagent_enabled: true,
    web_search_subagent_model: '',
    web_search_subagent_max_global: 3,
    web_search_subagent_max_per_run: 2,
    browser_enabled: false,
    browser_headed: false,
    browser_attach_live: false,
    browser_allowed_hosts: [],
    browser_installed: 'Google Chrome',
    browser_busy: false,
    ...overrides
  } as AppSettings;
}

beforeEach(() => {
  vi.clearAllMocks();
  app.applyAppSettings(settings());
});

describe('Browser settings', () => {
  it('defaults every browser control off and shows the detected browser', () => {
    const { getByLabelText, getByText } = render(BrowserSettings);
    expect((getByLabelText('Browser tools') as HTMLInputElement).checked).toBe(false);
    expect((getByLabelText('Headed browser') as HTMLInputElement).checked).toBe(false);
    expect((getByLabelText('Attach to a running browser') as HTMLInputElement).checked).toBe(false);
    expect(getByText(/Using Google Chrome/)).toBeTruthy();
  });

  it('turns the master switch on through the settings endpoint', async () => {
    vi.mocked(api.updateAppSettings).mockResolvedValue(settings({ browser_enabled: true }));
    const { getByLabelText } = render(BrowserSettings);
    await fireEvent.click(getByLabelText('Browser tools'));
    await waitFor(() => expect(api.updateAppSettings).toHaveBeenCalledWith({ browser_enabled: true }));
    expect(app.browserEnabled).toBe(true);
  });

  it('updates headed and live-attach independently', async () => {
    vi.mocked(api.updateAppSettings).mockResolvedValue(settings({ browser_headed: true }));
    const { getByLabelText, rerender } = render(BrowserSettings);
    await fireEvent.click(getByLabelText('Headed browser'));
    await waitFor(() => expect(api.updateAppSettings).toHaveBeenCalledWith({ browser_headed: true }));
    expect(app.browserHeaded).toBe(true);

    vi.mocked(api.updateAppSettings).mockResolvedValue(settings({ browser_attach_live: true }));
    await rerender({});
    await fireEvent.click(getByLabelText('Attach to a running browser'));
    await waitFor(() => expect(api.updateAppSettings).toHaveBeenCalledWith({ browser_attach_live: true }));
    expect(app.browserAttachLive).toBe(true);
  });

  it('normalizes and saves the allowlist', async () => {
    vi.mocked(api.updateAppSettings).mockResolvedValue(
      settings({ browser_allowed_hosts: ['127.0.0.1:4283', 'staging.example.com'] })
    );
    const { getByLabelText, getByRole } = render(BrowserSettings);
    const textarea = getByLabelText('Allowed browser hosts') as HTMLTextAreaElement;
    await fireEvent.input(textarea, { target: { value: ' 127.0.0.1:4283 ,\n\nStaging.Example.com ' } });
    await fireEvent.click(getByRole('button', { name: 'Save allowlist' }));
    await waitFor(() =>
      expect(api.updateAppSettings).toHaveBeenCalledWith({
        browser_allowed_hosts: ['127.0.0.1:4283', 'staging.example.com']
      })
    );
  });

  it('refuses an entry with a scheme instead of saving it', async () => {
    const { getByLabelText, getByRole, getByRole: role } = render(BrowserSettings);
    await fireEvent.input(getByLabelText('Allowed browser hosts'), {
      target: { value: 'http://127.0.0.1:4283' }
    });
    await fireEvent.click(getByRole('button', { name: 'Save allowlist' }));
    await waitFor(() => expect(role('alert')).toBeTruthy());
    expect(api.updateAppSettings).not.toHaveBeenCalled();
  });

  it('resets the profile only after confirmation', async () => {
    vi.mocked(api.resetBrowserProfile).mockResolvedValue({ reset: true });
    const { getByRole } = render(BrowserSettings);
    await fireEvent.click(getByRole('button', { name: /Reset browser profile/ }));
    await waitFor(() => expect(confirmDialog.ask).toHaveBeenCalled());
    await waitFor(() => expect(api.resetBrowserProfile).toHaveBeenCalledTimes(1));
  });

  it('does not reset when the confirmation is declined', async () => {
    vi.mocked(confirmDialog.ask).mockResolvedValueOnce(false);
    const { getByRole } = render(BrowserSettings);
    await fireEvent.click(getByRole('button', { name: /Reset browser profile/ }));
    await waitFor(() => expect(confirmDialog.ask).toHaveBeenCalled());
    expect(api.resetBrowserProfile).not.toHaveBeenCalled();
  });

  it('reports a missing browser instead of pretending it is installed', () => {
    app.applyAppSettings(settings({ browser_installed: null }));
    const { getByText } = render(BrowserSettings);
    expect(getByText(/No supported browser was found/)).toBeTruthy();
  });

  it('keeps unsaved allowlist typing when an unrelated browser setting changes', async () => {
    vi.mocked(api.updateAppSettings).mockResolvedValue(
      settings({ browser_allowed_hosts: ['draft.example'] })
    );
    const { getByLabelText, getByRole } = render(BrowserSettings);
    const textarea = getByLabelText('Allowed browser hosts') as HTMLTextAreaElement;
    await fireEvent.input(textarea, { target: { value: 'draft.example' } });

    app.applyAppSettings(settings({ browser_headed: true }));
    await waitFor(() => expect(app.browserHeaded).toBe(true));
    expect(textarea.value).toBe('draft.example');

    await fireEvent.click(getByRole('button', { name: 'Save allowlist' }));
    await waitFor(() =>
      expect(api.updateAppSettings).toHaveBeenCalledWith({ browser_allowed_hosts: ['draft.example'] })
    );
    expect(textarea.value).toBe('draft.example');
  });
});
