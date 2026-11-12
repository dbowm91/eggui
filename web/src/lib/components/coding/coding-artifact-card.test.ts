import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import CodingArtifactCard from './CodingArtifactCard.svelte';
import { ApiRequestError, type CodingArtifactPart, type CodingPreviewGrant } from '../../api';
import { app } from '../../app-state.svelte';

const previewOrigin = 'http://127.0.0.1:4175';

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

beforeEach(() => {
  app.hiddenCodingArtifactIds = [];
  app.codingRuntime = null;
});

function artifact(overrides: Partial<CodingArtifactPart> = {}): CodingArtifactPart {
  return {
    type: 'coding_artifact',
    artifact_id: 'art_1',
    attachment_id: 'att_1',
    library_asset_id: 'lib_1',
    workspace_id: 'ws_1',
    workspace_title: 'Pizza game workspace',
    title: 'Pizza Flappy Bird',
    kind: 'html',
    bytes: 12_345,
    entrypoint: true,
    previewable: true,
    ...overrides
  };
}

function grant(overrides: Partial<CodingPreviewGrant> = {}): CodingPreviewGrant {
  return {
    url: '/preview/token-1/',
    origin: previewOrigin,
    expires_at_ms: Date.now() + 3_600_000,
    ...overrides
  };
}

function renderCard(part: CodingArtifactPart = artifact()) {
  return render(CodingArtifactCard, { props: { artifact: part, previewOrigin } });
}

describe('CodingArtifactCard', () => {
  it('renders the title, kind, size and workspace without a preview', () => {
    const request = vi.spyOn(app, 'requestCodingArtifactPreview');
    const { container } = renderCard();
    expect(screen.getByRole('region', { name: 'Coding artifact' })).toBeTruthy();
    expect(screen.getByRole('heading', { name: 'Pizza Flappy Bird' })).toBeTruthy();
    expect(screen.getByText(/HTML page/)).toBeTruthy();
    expect(screen.getByText('Entry file', { exact: false })).toBeTruthy();
    expect(screen.getByText('12 KiB')).toBeTruthy();
    expect(screen.getByText('Pizza game workspace')).toBeTruthy();
    expect(container.querySelector('iframe')).toBeNull();
    expect(request).not.toHaveBeenCalled();
  });

  it('does not request a token or create the iframe until Preview is clicked', async () => {
    const request = vi.spyOn(app, 'requestCodingArtifactPreview').mockResolvedValue(grant());
    const { container } = renderCard();
    const preview = screen.getByRole('button', { name: 'Preview' });
    expect(preview.getAttribute('aria-expanded')).toBe('false');
    expect(request).not.toHaveBeenCalled();
    expect(container.querySelector('iframe')).toBeNull();

    await fireEvent.click(preview);
    await waitFor(() => expect(container.querySelector('iframe')).toBeTruthy());
    expect(request).toHaveBeenCalledTimes(1);
    expect(request).toHaveBeenCalledWith('art_1');

    const iframe = container.querySelector('iframe')!;
    const sandbox = iframe.getAttribute('sandbox') ?? '';
    expect(sandbox).toBe('allow-scripts allow-pointer-lock');
    expect(sandbox).not.toContain('allow-same-origin');
    expect(sandbox).not.toContain('allow-top-navigation');
    expect(sandbox).not.toContain('allow-forms');
    expect(sandbox).not.toContain('allow-popups');
    expect(iframe.getAttribute('title')).toBe('Preview of Pizza Flappy Bird');
    expect(iframe.getAttribute('src')).toBe('http://127.0.0.1:4175/preview/token-1/');
    expect(screen.getByRole('link', { name: 'Open in new tab' }).getAttribute('href'))
      .toBe('http://127.0.0.1:4175/preview/token-1/');
  });

  it('shows a loading state while the grant is pending', async () => {
    let resolve!: (value: CodingPreviewGrant) => void;
    vi.spyOn(app, 'requestCodingArtifactPreview').mockImplementation(
      () => new Promise<CodingPreviewGrant>(done => { resolve = done; })
    );
    const { container } = renderCard();
    await fireEvent.click(screen.getByRole('button', { name: 'Preview' }));
    expect(screen.getByRole('status').textContent).toContain('Loading preview');
    expect(container.querySelector('iframe')).toBeNull();
    resolve(grant());
    await waitFor(() => expect(container.querySelector('iframe')).toBeTruthy());
    expect(screen.queryByText(/Loading preview/)).toBeNull();
  });

  it('shows an error state when the grant request fails, and retries on demand', async () => {
    const request = vi.spyOn(app, 'requestCodingArtifactPreview')
      .mockRejectedValueOnce(new ApiRequestError(500, 'preview_failed', 'The preview could not be created.'))
      .mockResolvedValueOnce(grant());
    const { container } = renderCard();
    await fireEvent.click(screen.getByRole('button', { name: 'Preview' }));
    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toContain('The preview could not be created.');
    expect(container.querySelector('iframe')).toBeNull();

    await fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    await waitFor(() => expect(container.querySelector('iframe')).toBeTruthy());
    expect(request).toHaveBeenCalledTimes(2);
  });

  it('replaces an expired grant exactly once, then shows the error state', async () => {
    const request = vi.spyOn(app, 'requestCodingArtifactPreview')
      .mockResolvedValue(grant({ expires_at_ms: Date.now() - 1 }));
    const { container } = renderCard();
    await fireEvent.click(screen.getByRole('button', { name: 'Preview' }));
    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toContain('expired');
    expect(request).toHaveBeenCalledTimes(2);
    expect(container.querySelector('iframe')).toBeNull();
  });

  it('accepts a fresh grant after one expired grant', async () => {
    const request = vi.spyOn(app, 'requestCodingArtifactPreview')
      .mockResolvedValueOnce(grant({ expires_at_ms: Date.now() - 1 }))
      .mockResolvedValueOnce(grant());
    const { container } = renderCard();
    await fireEvent.click(screen.getByRole('button', { name: 'Preview' }));
    await waitFor(() => expect(container.querySelector('iframe')).toBeTruthy());
    expect(request).toHaveBeenCalledTimes(2);
  });

  it('uses the origin advertised by the grant when the app status has none', async () => {
    const request = vi.spyOn(app, 'requestCodingArtifactPreview').mockResolvedValue(grant());
    const { container } = render(CodingArtifactCard, { props: { artifact: artifact() } });
    await fireEvent.click(screen.getByRole('button', { name: 'Preview' }));
    await waitFor(() => expect(container.querySelector('iframe')).toBeTruthy());
    expect(request).toHaveBeenCalledTimes(1);
    expect(container.querySelector('iframe')?.getAttribute('src'))
      .toBe('http://127.0.0.1:4175/preview/token-1/');
  });

  it('reports a missing origin when neither the grant nor the status states one', async () => {
    const request = vi.spyOn(app, 'requestCodingArtifactPreview')
      .mockResolvedValue(grant({ origin: '' }));
    const { container } = render(CodingArtifactCard, { props: { artifact: artifact() } });
    await fireEvent.click(screen.getByRole('button', { name: 'Preview' }));
    expect(await screen.findByRole('alert')).toBeTruthy();
    expect(request).toHaveBeenCalledTimes(1);
    expect(screen.getByRole('alert').textContent).toContain('does not know the preview origin');
    expect(container.querySelector('iframe')).toBeNull();
  });

  it('tears the iframe down when the preview is hidden', async () => {
    vi.spyOn(app, 'requestCodingArtifactPreview').mockResolvedValue(grant());
    const { container } = renderCard();
    await fireEvent.click(screen.getByRole('button', { name: 'Preview' }));
    await waitFor(() => expect(container.querySelector('iframe')).toBeTruthy());
    await fireEvent.click(screen.getByRole('button', { name: 'Hide preview' }));
    expect(container.querySelector('iframe')).toBeNull();
    expect(screen.getByRole('button', { name: 'Preview' }).getAttribute('aria-expanded')).toBe('false');
  });

  it('downloads through the attachment route and forces non-images to download', () => {
    renderCard();
    const download = screen.getByRole('link', { name: 'Download' });
    expect(download.getAttribute('href')).toBe('/api/v1/attachments/att_1');
    expect(download.getAttribute('download')).toBe('Pizza Flappy Bird');
  });

  it('renders an image through the attachment URL without forcing a download', () => {
    const { container } = renderCard(artifact({ kind: 'image', title: 'Screenshot', previewable: false }));
    const image = container.querySelector('img')!;
    expect(image.getAttribute('src')).toBe('/api/v1/attachments/att_1');
    expect(image.getAttribute('alt')).toBe('Screenshot');
    expect(screen.getByRole('link', { name: 'Download' }).hasAttribute('download')).toBe(false);
    expect(screen.queryByRole('button', { name: 'Preview' })).toBeNull();
  });

  it('links to the Library focus query', () => {
    renderCard();
    expect(screen.getByRole('link', { name: 'Open in Library' }).getAttribute('href'))
      .toBe('#/library?asset=lib_1');
  });

  it('shows the removed-from-Library state when the link is gone', () => {
    renderCard(artifact({ library_asset_id: null }));
    expect(screen.getByText('Removed from Library')).toBeTruthy();
    expect(screen.queryByRole('link', { name: 'Open in Library' })).toBeNull();
    // Download survives a Library purge.
    expect(screen.getByRole('link', { name: 'Download' }).getAttribute('href'))
      .toBe('/api/v1/attachments/att_1');
  });

  it('continues editing with the prefilled prompt', async () => {
    const continueEditing = vi.spyOn(app, 'continueEditingCodingArtifact').mockResolvedValue(undefined);
    renderCard();
    await fireEvent.click(screen.getByRole('button', { name: 'Continue editing' }));
    expect(continueEditing).toHaveBeenCalledTimes(1);
    expect(continueEditing.mock.calls[0][0].title).toBe('Pizza Flappy Bird');
  });

  it('opens the workspace manager on the artifact workspace', async () => {
    const open = vi.spyOn(app, 'openCodingWorkspace').mockImplementation(() => undefined);
    renderCard();
    await fireEvent.click(screen.getByRole('button', { name: 'Open workspace' }));
    expect(open).toHaveBeenCalledTimes(1);
    expect(open.mock.calls[0][0]).toBe('ws_1');
  });

  it('removes the artifact from chat', async () => {
    const remove = vi.spyOn(app, 'removeCodingArtifact').mockResolvedValue(true);
    renderCard();
    await fireEvent.click(screen.getByRole('button', { name: 'Remove from chat' }));
    expect(remove).toHaveBeenCalledTimes(1);
    expect(remove).toHaveBeenCalledWith('art_1');
  });

  it('disables removal while the request is pending', async () => {
    let resolve!: (value: boolean) => void;
    vi.spyOn(app, 'removeCodingArtifact').mockImplementation(
      () => new Promise<boolean>(done => { resolve = done; })
    );
    renderCard();
    const button = screen.getByRole('button', { name: 'Remove from chat' });
    await fireEvent.click(button);
    await waitFor(() =>
      expect((screen.getByRole('button', { name: 'Removing…' }) as HTMLButtonElement).disabled).toBe(true)
    );
    resolve(true);
    await waitFor(() => expect(screen.getByRole('button', { name: 'Remove from chat' })).toBeTruthy());
  });

  it('degrades to download-only when the workspace is gone', () => {
    renderCard(artifact({ workspace_id: null }));
    expect(screen.getByRole('status').textContent).toContain('Source unavailable; download still works');
    expect(screen.queryByRole('button', { name: 'Preview' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Open workspace' })).toBeNull();
    expect(screen.getByRole('link', { name: 'Download' })).toBeTruthy();
    expect(screen.getByRole('link', { name: 'Open in Library' })).toBeTruthy();
  });

  it('degrades when HTML is not previewable', () => {
    renderCard(artifact({ previewable: false }));
    expect(screen.getByRole('status').textContent).toContain('Source unavailable; download still works');
    expect(screen.queryByRole('button', { name: 'Preview' })).toBeNull();
  });

  it('degrades at runtime when the server reports the source unavailable', async () => {
    vi.spyOn(app, 'requestCodingArtifactPreview').mockRejectedValue(
      new ApiRequestError(410, 'workspace_deleted', 'The workspace was deleted.')
    );
    renderCard();
    await fireEvent.click(screen.getByRole('button', { name: 'Preview' }));
    await waitFor(() =>
      expect(screen.getByRole('status').textContent).toContain('Source unavailable; download still works')
    );
    expect(screen.queryByRole('button', { name: 'Preview' })).toBeNull();
    expect(screen.getByRole('link', { name: 'Download' })).toBeTruthy();
  });

  it('keeps an unknown kind download-only', () => {
    const { container } = renderCard(artifact({ kind: 'file', title: 'bundle.bin' }));
    expect(screen.getByText(/File/)).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Preview' })).toBeNull();
    expect(container.querySelector('img')).toBeNull();
    expect(screen.getByRole('link', { name: 'Download' })).toBeTruthy();
  });

  it('treats every artifact string as untrusted text', () => {
    const payload = '<img src=x onerror="globalThis.__artifactXss=1"><script>bad()</script>';
    const { container } = renderCard(artifact({ title: payload }));
    expect(container.querySelector('script')).toBeNull();
    expect(container.querySelectorAll('img')).toHaveLength(0);
    expect(screen.getByRole('heading', { name: payload })).toBeTruthy();
  });
});
