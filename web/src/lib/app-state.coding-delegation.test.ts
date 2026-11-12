import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { app } from './app-state.svelte';
import { toasts } from './toasts.svelte';
import type { AppSettings } from './api';

function settings(overrides: Partial<AppSettings> = {}): AppSettings {
  return {
    web_search_enabled: true,
    memory_enabled: true,
    memory_auto_capture: true,
    memory_sensitive_auto_capture: false,
    web_search_max_tier: 'thorough',
    web_search_standard_deadline_seconds: 120,
    web_search_thorough_deadline_seconds: 600,
    deep_research_deadline_seconds: 1200,
    web_search_subagent_enabled: true,
    web_search_subagent_model: '',
    web_search_subagent_max_global: 4,
    web_search_subagent_max_per_run: 2,
    coding_workspace_ttl_days: 0,
    coding_max_workspaces: 8,
    coding_max_running_workspaces: 2,
    coding_idle_stop_minutes: 15,
    coding_workspace_cpus: 2,
    coding_workspace_memory_mb: 4096,
    coding_workspace_home_mb: 2048,
    coding_model: '',
    coding_agent: 'build',
    coding_network_mode: 'allow',
    coding_proxy_url: '',
    coding_turn_timeout_seconds: 1800,
    coding_max_calls_per_run: 3,
    ...overrides
  };
}

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });
}

beforeEach(() => {
  toasts.clear();
  app.applyAppSettings(settings());
  app.codingDelegationSettingsBusy = '';
  app.codingImage = null;
  app.codingWorkspaceManagerOpen = false;
  app.codingWorkspaceFocusId = '';
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe('coding delegation settings state', () => {
  it('mirrors the top-level delegation settings', () => {
    app.applyAppSettings(settings({
      coding_model: 'c1::anthropic/claude-sonnet-4',
      coding_agent: 'review',
      coding_network_mode: 'proxy',
      coding_proxy_url: 'https://proxy.example:8443',
      coding_turn_timeout_seconds: 900,
      coding_max_calls_per_run: 2
    }));
    expect(app.codingModel).toBe('c1::anthropic/claude-sonnet-4');
    expect(app.codingAgent).toBe('review');
    expect(app.codingNetworkMode).toBe('proxy');
    expect(app.codingProxyUrl).toBe('https://proxy.example:8443');
    expect(app.codingTurnTimeoutSeconds).toBe(900);
    expect(app.codingMaxCallsPerRun).toBe(2);
  });

  it('falls back to the nested coding block and then the defaults', () => {
    app.applyAppSettings(settings({
      coding_model: undefined,
      coding_agent: undefined,
      coding_network_mode: undefined,
      coding_proxy_url: undefined,
      coding_turn_timeout_seconds: undefined,
      coding_max_calls_per_run: undefined,
      coding: {
        enabled: true,
        runtime: {
          supported: true,
          setup_state: 'ready',
          helper_version: '0.1.0',
          containerization_commit: null,
          kernel_version: '6.1',
          initfs_version: null,
          image_store_ok: true,
          active_helpers: 0,
          bytes: 0,
          current: '0.1.0',
          versions: ['0.1.0'],
          issues: [],
          last_error: null,
          os_version: '26.6.2'
        },
        coding_model: 'c2::model',
        coding_network_mode: 'offline',
        coding_turn_timeout_seconds: 600,
        coding_max_calls_per_run: 5,
        coding_image: {
          reference: 'ghcr.io/eggui/coding:1',
          digest: 'sha256:fixture',
          size_bytes: 4096,
          pinned: true
        }
      }
    }));
    expect(app.codingModel).toBe('c2::model');
    expect(app.codingAgent).toBe('build');
    expect(app.codingNetworkMode).toBe('offline');
    expect(app.codingTurnTimeoutSeconds).toBe(600);
    expect(app.codingMaxCallsPerRun).toBe(5);
    expect(app.codingImage?.digest).toBe('sha256:fixture');
    expect(app.codingImage?.pinned).toBe(true);
  });

  it('bounds invalid values instead of accepting them', () => {
    app.applyAppSettings(settings({
      coding_agent: '   ',
      coding_network_mode: 'bogus' as never,
      coding_turn_timeout_seconds: 10,
      coding_max_calls_per_run: 9
    }));
    expect(app.codingAgent).toBe('build');
    expect(app.codingNetworkMode).toBe('allow');
    expect(app.codingTurnTimeoutSeconds).toBe(1800);
    expect(app.codingMaxCallsPerRun).toBe(3);
  });

  it('patches the settings and mirrors the server response', async () => {
    const fetchMock = vi.fn().mockResolvedValue(json(settings({
      coding_model: 'c1::model',
      coding_network_mode: 'proxy',
      coding_proxy_url: 'https://proxy.example',
      coding_turn_timeout_seconds: 1200,
      coding_max_calls_per_run: 4
    })));
    vi.stubGlobal('fetch', fetchMock);
    await expect(app.updateCodingDelegationSettings({
      coding_model: 'c1::model',
      coding_network_mode: 'proxy',
      coding_proxy_url: 'https://proxy.example',
      coding_turn_timeout_seconds: 1200,
      coding_max_calls_per_run: 4
    }, 'Coding settings saved.')).resolves.toBe(true);
    expect(JSON.parse(String(fetchMock.mock.calls[0][1].body))).toEqual({
      coding_model: 'c1::model',
      coding_network_mode: 'proxy',
      coding_proxy_url: 'https://proxy.example',
      coding_turn_timeout_seconds: 1200,
      coding_max_calls_per_run: 4
    });
    expect(app.codingModel).toBe('c1::model');
    expect(app.codingNetworkMode).toBe('proxy');
    expect(app.codingMaxCallsPerRun).toBe(4);
    expect(app.codingDelegationSettingsBusy).toBe('');
    expect(toasts.items.some(item => item.message === 'Coding settings saved.')).toBe(true);
  });

  it('reports a failed settings save without changing the draft state', async () => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(json({
      version: 1,
      code: 'empty_patch',
      message: 'Provide at least one settings field to update.'
    }, 400)));
    await expect(app.updateCodingDelegationSettings({ coding_model: 'c1::model' })).resolves.toBe(false);
    expect(app.codingModel).toBe('');
    expect(app.codingDelegationSettingsBusy).toBe('');
    expect(toasts.items.some(item => item.kind === 'error')).toBe(true);
  });

  it('does nothing for an empty patch', async () => {
    const fetchMock = vi.fn();
    vi.stubGlobal('fetch', fetchMock);
    await expect(app.updateCodingDelegationSettings({})).resolves.toBe(true);
    expect(fetchMock).not.toHaveBeenCalled();
  });
});

describe('coding result messages', () => {
  it('reads the bounded coding result part from a message', () => {
    const content = JSON.stringify([
      { type: 'text', text: 'Built the game.' },
      {
        type: 'coding_result',
        workspace_id: 'ws_1',
        workspace_title: 'Pizza game',
        summary: 'Built it.',
        changed_files: ['index.html'],
        elapsed_seconds: 12,
        warnings: []
      }
    ]);
    const parsed = app.messageCodingResult(content);
    expect(parsed?.workspace_id).toBe('ws_1');
    expect(parsed?.changed_files).toEqual(['index.html']);
    expect(parsed?.elapsed_seconds).toBe(12);
  });

  it('returns null for other messages', () => {
    expect(app.messageCodingResult(JSON.stringify([{ type: 'text', text: 'hi' }]))).toBeNull();
    expect(app.messageCodingResult('not json')).toBeNull();
  });
});

describe('coding workspace focus', () => {
  it('opens the manager focused on the requested workspace', () => {
    app.openCodingWorkspace('ws_42');
    expect(app.codingWorkspaceManagerOpen).toBe(true);
    expect(app.codingWorkspaceFocusId).toBe('ws_42');
    app.closeCodingWorkspaceManager();
    expect(app.codingWorkspaceManagerOpen).toBe(false);
    expect(app.codingWorkspaceFocusId).toBe('');
  });
});
