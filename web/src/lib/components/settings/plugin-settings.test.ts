import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import PluginSettings from './PluginSettings.svelte';
import { app } from '../../app-state.svelte';
import { confirmDialog } from '../../confirm.svelte';
import type { PluginSummary, PluginTool } from '../../api';

const plugin: PluginSummary = {
  id: 'fixture',
  name: 'Fixture weather',
  url: 'http://127.0.0.1:4176/mcp',
  enabled: true,
  connected: true,
  tool_count: 1,
  last_error_class: null
};

const tool: PluginTool = {
  name: 'get_weather',
  namespaced_name: 'plugin__fixture__get_weather',
  description: 'Current weather for a place.',
  input_schema: {},
  visibility: ['model', 'app'],
  ui: {
    resource_id: 'r1',
    resource_uri: 'ui://fixture/weather',
    permissions: ['clipboardWrite'],
    csp: { connect_domains: ['https://api.example.com'], resource_domains: ['https://cdn.example.com'] }
  }
};

beforeEach(() => {
  app.plugins = [plugin];
  app.pluginsLoaded = true;
  app.pluginsError = '';
  app.pluginBusyId = '';
  app.pluginAddBusy = false;
  vi.spyOn(app, 'pluginTools').mockResolvedValue({ plugin, tools: [tool] });
});

afterEach(() => {
  cleanup();
  confirmDialog.cancel();
  app.plugins = [];
  app.pluginBusyId = '';
  app.pluginAddBusy = false;
  app.online = false;
  vi.restoreAllMocks();
});

describe('PluginSettings', () => {
  it('lists a plugin with its id, URL, tool count and declared domains', async () => {
    const { container } = render(PluginSettings);
    await waitFor(() => expect(container.textContent).toContain('https://api.example.com'));
    expect(container.textContent).toContain('Fixture weather');
    expect(container.textContent).toContain('fixture');
    expect(container.textContent).toContain('http://127.0.0.1:4176/mcp');
    expect(container.textContent).toContain('1 tool');
    expect(container.textContent).toContain('plugin__fixture__get_weather');
    expect(container.textContent).toContain('sandbox');
  });

  it('tests a plugin through the app API', async () => {
    vi.spyOn(app, 'testPlugin').mockResolvedValue({ ...plugin, tool_count: 2 });
    render(PluginSettings);
    await fireEvent.click(screen.getByRole('button', { name: /Test/ }));
    expect(app.testPlugin).toHaveBeenCalledWith('fixture');
  });

  it('disables a plugin without a consent dialog', async () => {
    vi.spyOn(app, 'updatePlugin').mockResolvedValue({ ...plugin, enabled: false });
    const ask = vi.spyOn(confirmDialog, 'ask');
    render(PluginSettings);
    await fireEvent.click(screen.getByLabelText('Enable Fixture weather'));
    expect(ask).not.toHaveBeenCalled();
    expect(app.updatePlugin).toHaveBeenCalledWith('fixture', { enabled: false });
  });

  it('asks before removing and explains that messages stay readable', async () => {
    vi.spyOn(app, 'removePlugin').mockResolvedValue(true);
    const ask = vi.spyOn(confirmDialog, 'ask').mockResolvedValue(true);
    render(PluginSettings);
    await fireEvent.click(screen.getByRole('button', { name: /Remove/ }));
    expect(ask).toHaveBeenCalledTimes(1);
    const options = ask.mock.calls[0][0];
    expect(options.danger).toBe(true);
    expect(options.message).toContain('Existing messages stay readable');
    expect(app.removePlugin).toHaveBeenCalledWith('fixture');
  });

  it('adds a plugin with a derived id after confirming sandbox execution and review', async () => {
    app.plugins = [];
    vi.spyOn(app, 'addPlugin').mockResolvedValue({ ...plugin, id: 'local-weather' });
    vi.spyOn(app, 'updatePlugin').mockResolvedValue({ ...plugin, id: 'local-weather' });
    const ask = vi.spyOn(confirmDialog, 'ask').mockResolvedValue(true);
    const { container } = render(PluginSettings);

    await fireEvent.input(screen.getByPlaceholderText('Local weather'), { target: { value: 'Local Weather' } });
    await fireEvent.input(screen.getByPlaceholderText('http://127.0.0.1:8765/mcp'), { target: { value: 'http://127.0.0.1:8765/mcp' } });
    await fireEvent.submit(container.querySelector('form') as HTMLFormElement);

    await waitFor(() => expect(app.addPlugin).toHaveBeenCalledTimes(1));
    expect(app.addPlugin).toHaveBeenCalledWith({
      id: 'local-weather',
      name: 'Local Weather',
      url: 'http://127.0.0.1:8765/mcp',
      enabled: true
    });
    const addCopy = ask.mock.calls[0][0];
    expect(addCopy.message).toContain('Plugin code runs in a sandbox');
    expect(addCopy.message).toContain('http://127.0.0.1:8765/mcp');
    await waitFor(() => expect(ask).toHaveBeenCalledTimes(2));
    const review = ask.mock.calls[1][0];
    expect(review.message).toContain('Tools found: 1');
    expect(review.message).toContain('Declared network domains: https://api.example.com');
    expect(review.message).toContain('sandbox');
    expect(app.updatePlugin).not.toHaveBeenCalled();
  });

  it('rejects a non-loopback URL before any request', async () => {
    app.plugins = [];
    const addPlugin = vi.spyOn(app, 'addPlugin');
    const ask = vi.spyOn(confirmDialog, 'ask');
    render(PluginSettings);
    await fireEvent.input(screen.getByPlaceholderText('Local weather'), { target: { value: 'Remote' } });
    await fireEvent.input(screen.getByPlaceholderText('http://127.0.0.1:8765/mcp'), { target: { value: 'https://example.com/mcp' } });
    await fireEvent.submit(screen.getByRole('button', { name: 'Add plugin' }).closest('form') as HTMLFormElement);
    await waitFor(() => expect(screen.getByRole('alert').textContent).toContain('loopback'));
    expect(addPlugin).not.toHaveBeenCalled();
    expect(ask).not.toHaveBeenCalled();
  });

  it('disables every plugin action while one action is busy', async () => {
    app.plugins = [plugin, { ...plugin, id: 'other', name: 'Other plugin' }];
    app.pluginsLoaded = true;
    app.online = true;
    app.pluginBusyId = 'fixture';
    const { container } = render(PluginSettings);
    await waitFor(() => expect(container.textContent).toContain('Other plugin'));
    expect((screen.getByRole('button', { name: /Testing…/ }) as HTMLButtonElement).disabled).toBe(true);
    for (const button of screen.getAllByRole('button', { name: /Test|Testing/ })) {
      expect((button as HTMLButtonElement).disabled).toBe(true);
    }
    for (const button of screen.getAllByRole('button', { name: /Remove/ })) {
      expect((button as HTMLButtonElement).disabled).toBe(true);
    }
    for (const checkbox of screen.getAllByRole('checkbox')) {
      expect((checkbox as HTMLInputElement).disabled).toBe(true);
    }
    const add = screen.getByRole('button', { name: 'Add plugin' }) as HTMLButtonElement;
    expect(add.disabled).toBe(true);

    app.pluginBusyId = '';
    await waitFor(() => expect((screen.getByRole('button', { name: 'Add plugin' }) as HTMLButtonElement).disabled).toBe(false));
    for (const button of screen.getAllByRole('button', { name: /Test/ })) {
      expect((button as HTMLButtonElement).disabled).toBe(false);
    }
    for (const checkbox of screen.getAllByRole('checkbox')) {
      expect((checkbox as HTMLInputElement).disabled).toBe(false);
    }
  });
});