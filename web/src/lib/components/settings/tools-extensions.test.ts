import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, waitFor } from '@testing-library/svelte';

vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return {
    ...actual,
    mcpList: vi.fn(),
    pluginTools: vi.fn()
  };
});

import * as api from '../../api';
import { app } from '../../app-state.svelte';
import { McpServersState } from '../../mcp-state.svelte';
import { ToolsState } from '../../tools-state.svelte';
import ToolsExtensions from './ToolsExtensions.svelte';
import type { PluginSummary } from '../../api';

function plugin(overrides: Partial<PluginSummary> = {}): PluginSummary {
  return {
    id: 'fixture',
    name: 'Fixture',
    url: 'http://127.0.0.1:4176/mcp',
    enabled: true,
    connected: true,
    tool_count: 1,
    last_error_class: null,
    ...overrides
  };
}

const mcpList = vi.mocked(api.mcpList);
const pluginTools = vi.mocked(api.pluginTools);

beforeEach(() => {
  vi.clearAllMocks();
  mcpList.mockResolvedValue({ servers: [], available: true, enabled: false });
  pluginTools.mockResolvedValue({ plugin: plugin(), tools: [] });
  app.browserInstalled = null;
  app.browserEnabled = false;
  app.browserAllowedHosts = [];
  app.plugins = [];
  app.pluginsLoaded = false;
  app.pluginsError = '';
});

afterEach(() => cleanup());

/** The tools store says whether this build carries MCP at all. */
async function mount(options: { mcpAvailable?: boolean } = {}) {
  const store = new ToolsState();
  store.loaded = true;
  store.mcpAvailable = options.mcpAvailable ?? true;
  const mcpStore = new McpServersState();
  const view = render(ToolsExtensions, { props: { store, mcpStore } });
  return { store, mcpStore, ...view };
}

describe('ToolsExtensions', () => {
  it('opens closed and lists the three blocks with a summary each', async () => {
    const { getByRole, container } = await mount();
    const browser = getByRole('button', { name: /^Browser settings/ });
    expect(browser.getAttribute('aria-expanded')).toBe('false');
    expect(browser.getAttribute('aria-controls')).toBe('tools-extension-browser');
    expect(getByRole('button', { name: /^Plugins settings/ })).toBeTruthy();
    expect(getByRole('button', { name: /^MCP servers/ })).toBeTruthy();
    // The summary is derived from the state, not written down.
    expect(browser.textContent).toContain('no browser found · browser tools off · 0 allowed hosts');
    // Deferred, not removed: every block is hidden, not absent.
    expect(container.querySelectorAll('.tools-extension[hidden]')).toHaveLength(3);
  });

  it('opens one block with one interaction and closes it with the same control', async () => {
    const { getByRole, container } = await mount();
    const control = getByRole('button', { name: /^Browser settings/ });
    await fireEvent.click(control);
    expect(control.getAttribute('aria-expanded')).toBe('true');
    expect(container.querySelector('#tools-extension-browser')?.hasAttribute('hidden')).toBe(false);
    expect(container.querySelector('#tools-extension-plugins')?.hasAttribute('hidden')).toBe(true);
    expect(container.querySelector('#tools-extension-mcp')?.hasAttribute('hidden')).toBe(true);
    await fireEvent.click(control);
    expect(control.getAttribute('aria-expanded')).toBe('false');
    expect(container.querySelector('#tools-extension-browser')?.hasAttribute('hidden')).toBe(true);
  });

  it('defers a block without removing a control of it', async () => {
    const { container } = await mount();
    const browser = container.querySelector('#tools-extension-browser') as HTMLElement;
    expect(browser.querySelectorAll('.settings-row').length).toBe(5);
    expect(browser.querySelector('input[type="checkbox"]')).toBeTruthy();
    expect(browser.querySelector('h3')).toBeTruthy();
    const plugins = container.querySelector('#tools-extension-plugins') as HTMLElement;
    expect(plugins.querySelector('#plugin-add-title')).toBeTruthy();
    const mcp = container.querySelector('#tools-extension-mcp') as HTMLElement;
    expect(mcp.querySelector('[data-testid="mcp-kill-switch"]')).toBeTruthy();
  });

  it('the summaries follow the state they are derived from', async () => {
    const { getByRole } = await mount();
    app.browserInstalled = '/Applications/Google Chrome.app';
    app.browserEnabled = true;
    app.browserAllowedHosts = ['localhost', 'example.com'];
    app.plugins = [plugin(), plugin({ id: 'off', enabled: false })];
    app.pluginsLoaded = true;
    await waitFor(() => {
      expect(getByRole('button', { name: /^Browser settings/ }).textContent)
        .toContain('/Applications/Google Chrome.app · browser tools on · 2 allowed hosts');
      expect(getByRole('button', { name: /^Plugins settings/ }).textContent)
        .toContain('2 configured · 1 enabled');
    });
  });

  it('the MCP summary waits for the list and then counts it', async () => {
    const { getByRole } = await mount();
    expect(getByRole('button', { name: /^MCP servers/ }).textContent).toContain('loading');
    await waitFor(() => {
      expect(getByRole('button', { name: /^MCP servers/ }).textContent).toContain('no servers configured');
    });
  });

  it('says so when the build carries no MCP', async () => {
    const { getByRole, getByText, container } = await mount({ mcpAvailable: false });
    expect(getByRole('button', { name: /^MCP servers/ }).textContent).toContain('not available in this build');
    expect(getByText(/MCP servers are not available in this build/)).toBeTruthy();
    expect(container.querySelector('[data-testid="mcp-kill-switch"]')).toBeNull();
  });
});
