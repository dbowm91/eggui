import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { app } from './app-state.svelte';
import { toasts } from './toasts.svelte';
import type { AppSettings, CodingRuntimeStatus } from './api';

function runtime(overrides: Partial<CodingRuntimeStatus> = {}): CodingRuntimeStatus {
  return {
    supported: true,
    setup_state: 'ready',
    helper_version: '1',
    containerization_commit: null,
    kernel_version: null,
    initfs_version: null,
    image_store_ok: true,
    active_helpers: 0,
    bytes: 0,
    current: '1',
    versions: ['1'],
    issues: [],
    last_error: null,
    os_version: 'macOS',
    preview_origin: null,
    ...overrides
  };
}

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

function artifactPart(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    type: 'coding_artifact',
    artifact_id: 'art_1',
    attachment_id: 'att_1',
    library_asset_id: 'lib_1',
    workspace_id: 'ws_1',
    workspace_title: 'Pizza game',
    title: 'Pizza Flappy Bird',
    kind: 'html',
    bytes: 100,
    entrypoint: true,
    previewable: true,
    ...overrides
  };
}

beforeEach(() => {
  toasts.clear();
  app.applyAppSettings(settings());
  app.hiddenCodingArtifactIds = [];
  app.messageDraft = '';
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe('coding artifact messages', () => {
  it('reads every artifact part in a message', () => {
    const content = JSON.stringify([
      { type: 'text', text: 'Built it.' },
      artifactPart(),
      artifactPart({ artifact_id: 'art_2', title: 'Manifest', kind: 'file' })
    ]);
    expect(app.messageCodingArtifacts(content).map(part => part.artifact_id))
      .toEqual(['art_1', 'art_2']);
    expect(app.messageCodingArtifacts('not json')).toEqual([]);
  });

  it('hides an artifact removed from chat without a reload', () => {
    const content = JSON.stringify([artifactPart(), artifactPart({ artifact_id: 'art_2' })]);
    app.hiddenCodingArtifactIds = ['art_1'];
    expect(app.messageCodingArtifacts(content).map(part => part.artifact_id)).toEqual(['art_2']);
  });
});

describe('coding preview origin', () => {
  it('reads the loopback origin from the runtime status', () => {
    app.applyAppSettings(settings({
      coding: {
        enabled: true,
        runtime: runtime({ preview_origin: 'http://127.0.0.1:4175' }),
        coding_image: { reference: null, digest: null, size_bytes: 0, pinned: false }
      }
    }));
    expect(app.codingPreviewOrigin).toBe('http://127.0.0.1:4175');
  });

  it('never guesses an origin when the server does not advertise one', () => {
    app.applyAppSettings(settings({
      coding: { enabled: true, runtime: runtime({ preview_origin: null }), coding_image: { reference: null, digest: null, size_bytes: 0, pinned: false } }
    }));
    expect(app.codingPreviewOrigin).toBe('');
    app.codingRuntime = runtime({ preview_origin: 'https://example.test' });
    expect(app.codingPreviewOrigin).toBe('');
  });
});

describe('requestCodingArtifactPreview', () => {
  it('returns the validated relative grant', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(
      JSON.stringify({ url: '/preview/tok/', origin: 'http://127.0.0.1:4175', expires_at_ms: 4_000 }),
      { status: 200, headers: { 'Content-Type': 'application/json' } }
    ));
    vi.stubGlobal('fetch', fetchMock);
    await expect(app.requestCodingArtifactPreview('art/1')).resolves.toEqual({
      url: '/preview/tok/',
      origin: 'http://127.0.0.1:4175',
      expires_at_ms: 4_000
    });
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/coding/artifacts/art%2F1/preview');
    expect(fetchMock.mock.calls[0][1].method).toBe('POST');
  });

  it('rejects a malformed grant instead of framing it', async () => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(
      JSON.stringify({ url: '' }),
      { status: 200, headers: { 'Content-Type': 'application/json' } }
    )));
    await expect(app.requestCodingArtifactPreview('art_1')).rejects.toThrow('could not be read');
  });
});

describe('removeCodingArtifact', () => {
  it('removes the card from chat and leaves the Library copy', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal('fetch', fetchMock);
    await expect(app.removeCodingArtifact('art_1')).resolves.toBe(true);
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/coding/artifacts/art_1');
    expect(fetchMock.mock.calls[0][1].method).toBe('DELETE');
    expect(app.hiddenCodingArtifactIds).toEqual(['art_1']);
    expect(toasts.items.some(item => item.kind === 'success')).toBe(true);
    expect(toasts.items.some(item => /Library copy is unchanged/.test(item.message))).toBe(true);
  });

  it('treats an already-removed artifact as removed', async () => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(
      JSON.stringify({ code: 'not_found', message: 'gone' }),
      { status: 404, headers: { 'Content-Type': 'application/json' } }
    )));
    await expect(app.removeCodingArtifact('art_1')).resolves.toBe(true);
    expect(app.hiddenCodingArtifactIds).toEqual(['art_1']);
  });

  it('keeps the card visible when the request fails', async () => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(
      JSON.stringify({ code: 'store_error', message: 'The artifact could not be removed.' }),
      { status: 500, headers: { 'Content-Type': 'application/json' } }
    )));
    await expect(app.removeCodingArtifact('art_1')).resolves.toBe(false);
    expect(app.hiddenCodingArtifactIds).toEqual([]);
    expect(toasts.items.some(item => item.kind === 'error')).toBe(true);
  });
});

describe('continueEditingCodingArtifact', () => {
  it('prefills the composer prompt and leaves it unfinished', async () => {
    await app.continueEditingCodingArtifact({
      type: 'coding_artifact',
      artifact_id: 'art_1',
      attachment_id: 'att_1',
      library_asset_id: 'lib_1',
      workspace_id: 'ws_1',
      workspace_title: 'Pizza game',
      title: 'Pizza Flappy Bird',
      kind: 'html',
      bytes: 100,
      entrypoint: true,
      previewable: true
    });
    expect(app.messageDraft).toBe('Continue editing Pizza Flappy Bird in its workspace: ');
    expect(app.editingMessageId).toBe('');
  });
});
