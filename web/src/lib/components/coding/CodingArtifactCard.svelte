<script lang="ts">
  import {
    Code2,
    Download,
    ExternalLink,
    FileArchive,
    FileImage,
    FileText,
    Library,
    MessageSquarePlus,
    Trash2,
    TriangleAlert
  } from '@lucide/svelte';
  import type { CodingArtifactPart, CodingPreviewGrant } from '../../api';
  import { app } from '../../app-state.svelte';
  import {
    codingArtifactAttachmentUrl,
    codingArtifactCanPreview,
    codingArtifactContinuePrompt,
    codingArtifactDownloadUrl,
    codingArtifactIsImage,
    codingArtifactKindLabel,
    codingArtifactLibraryHref,
    codingArtifactSizeLabel,
    normalizePreviewOrigin,
    previewFailureIsSourceUnavailable,
    previewGrantIsExpired,
    resolvePreviewUrl
  } from '../../coding-artifacts';

  type Props = {
    artifact: CodingArtifactPart;
    /** Tests and embeds may supply the origin; production reads the runtime status. */
    previewOrigin?: string;
  };

  let { artifact, previewOrigin = '' }: Props = $props();

  type PreviewPhase = 'idle' | 'loading' | 'ready' | 'error';

  let expanded = $state(false);
  let phase = $state<PreviewPhase>('idle');
  let grant = $state<CodingPreviewGrant | null>(null);
  let errorMessage = $state('');
  let runtimeUnavailable = $state(false);
  let removing = $state(false);

  const statusOrigin = $derived(previewOrigin || app.codingPreviewOrigin);
  // The grant states the authoritative sandbox origin; the runtime status is a
  // fallback for servers that only advertise it once.
  const grantOrigin = $derived(normalizePreviewOrigin(grant?.origin ?? '') || statusOrigin);
  const previewUrl = $derived(grant ? resolvePreviewUrl(grant.url, grantOrigin) : '');
  const frameId = $derived(`coding-artifact-preview-${artifact.artifact_id}`);
  // Null links are the backend's persisted signal that the workspace or the
  // Library asset is gone; the rest of the card stays usable.
  const declaredUnavailable = $derived(
    artifact.workspace_id === null || (artifact.kind === 'html' && !artifact.previewable)
  );
  const sourceUnavailable = $derived(declaredUnavailable || runtimeUnavailable);
  const canPreview = $derived(codingArtifactCanPreview(artifact) && !sourceUnavailable);
  const downloadUrl = $derived(codingArtifactDownloadUrl(artifact.attachment_id));
  const imageUrl = $derived(codingArtifactAttachmentUrl(artifact));
  const libraryHref = $derived(
    artifact.library_asset_id ? codingArtifactLibraryHref(artifact.library_asset_id) : ''
  );
  const continueHint = $derived(codingArtifactContinuePrompt(artifact.title));

  function fail(message: string) {
    errorMessage = message;
    phase = 'error';
  }

  /**
   * Lazy by contract: no token request and no iframe until the owner opens the
   * preview. A stored grant is reused until it expires; an expired grant is
   * replaced exactly once before the error state is shown.
   */
  async function ensurePreview(force = false) {
    if (sourceUnavailable) return;
    if (!canPreview) return;
    if (!force && grant && !previewGrantIsExpired(grant)) {
      phase = 'ready';
      return;
    }
    phase = 'loading';
    errorMessage = '';
    try {
      let next = await app.requestCodingArtifactPreview(artifact.artifact_id);
      if (previewGrantIsExpired(next)) {
        // One fresh token for an expired grant, then the error state.
        next = await app.requestCodingArtifactPreview(artifact.artifact_id);
      }
      if (previewGrantIsExpired(next)) {
        fail('The preview link has expired. Try again.');
        return;
      }
      const base = normalizePreviewOrigin(next.origin) || statusOrigin;
      if (!base) {
        fail('Preview is unavailable because the app does not know the preview origin.');
        return;
      }
      grant = next;
      phase = 'ready';
    } catch (cause) {
      if (previewFailureIsSourceUnavailable(cause)) {
        runtimeUnavailable = true;
        expanded = false;
        grant = null;
        phase = 'idle';
        return;
      }
      fail(cause instanceof Error && cause.message ? cause.message : 'The preview could not be opened.');
    }
  }

  async function togglePreview() {
    if (expanded) {
      // Tearing the iframe down stops generated code from running in the app.
      expanded = false;
      phase = 'idle';
      grant = null;
      return;
    }
    expanded = true;
    await ensurePreview();
  }

  async function removeFromChat() {
    removing = true;
    try {
      await app.removeCodingArtifact(artifact.artifact_id);
    } finally {
      removing = false;
    }
  }

  function openWorkspace(trigger: HTMLElement) {
    if (!artifact.workspace_id) return;
    app.openCodingWorkspace(artifact.workspace_id, trigger);
  }
</script>

<section
  class="coding-artifact"
  aria-label="Coding artifact"
  data-artifact-id={artifact.artifact_id}
  data-kind={artifact.kind}
>
  <header class="coding-artifact-head">
    <div class="coding-artifact-title">
      <span class="coding-artifact-kicker">
        {#if artifact.kind === 'image'}
          <FileImage class="icon-sm" aria-hidden="true" />
        {:else if artifact.kind === 'pdf'}
          <FileText class="icon-sm" aria-hidden="true" />
        {:else if artifact.kind === 'archive'}
          <FileArchive class="icon-sm" aria-hidden="true" />
        {:else}
          <Code2 class="icon-sm" aria-hidden="true" />
        {/if}
        {codingArtifactKindLabel(artifact.kind)}{#if artifact.entrypoint && artifact.kind === 'html'} · Entry file{/if}
      </span>
      <h3 dir="auto">{artifact.title}</h3>
      {#if artifact.workspace_title}
        <p class="coding-artifact-workspace" dir="auto">{artifact.workspace_title}</p>
      {/if}
    </div>
    <span class="coding-artifact-size">{codingArtifactSizeLabel(artifact.bytes)}</span>
  </header>

  {#if codingArtifactIsImage(artifact)}
    <img
      class="coding-artifact-image"
      src={imageUrl}
      alt={artifact.title}
      loading="lazy"
      decoding="async"
    />
  {/if}

  {#if sourceUnavailable}
    <p class="coding-artifact-note coding-artifact-warning" role="status">
      <TriangleAlert class="icon-sm" aria-hidden="true" /> Source unavailable; download still works
    </p>
  {/if}

  <div class="coding-artifact-actions">
    {#if canPreview}
      <button
        class="btn btn--secondary btn--sm"
        type="button"
        aria-expanded={expanded}
        aria-controls={expanded ? frameId : undefined}
        onclick={() => void togglePreview()}
      >
        {expanded ? 'Hide preview' : 'Preview'}
      </button>
    {/if}
    <a
      class="btn btn--secondary btn--sm"
      href={downloadUrl}
      download={artifact.kind === 'image' ? undefined : artifact.title}
    >
      <Download class="icon-sm" aria-hidden="true" /> Download
    </a>
    {#if libraryHref}
      <a class="btn btn--secondary btn--sm" href={libraryHref}>
        <Library class="icon-sm" aria-hidden="true" /> Open in Library
      </a>
    {:else}
      <span class="coding-artifact-note">Removed from Library</span>
    {/if}
    <button
      class="btn btn--secondary btn--sm"
      type="button"
      title={continueHint}
      onclick={() => void app.continueEditingCodingArtifact(artifact)}
    >
      <MessageSquarePlus class="icon-sm" aria-hidden="true" /> Continue editing
    </button>
    {#if artifact.workspace_id}
      <button
        class="btn btn--secondary btn--sm"
        type="button"
        onclick={(event) => openWorkspace(event.currentTarget as HTMLElement)}
      >
        <ExternalLink class="icon-sm" aria-hidden="true" /> Open workspace
      </button>
    {/if}
    <button
      class="btn btn--danger btn--sm"
      type="button"
      disabled={removing}
      onclick={() => void removeFromChat()}
    >
      <Trash2 class="icon-sm" aria-hidden="true" /> {removing ? 'Removing…' : 'Remove from chat'}
    </button>
  </div>

  {#if expanded}
    <div class="coding-artifact-preview" id={frameId}>
      {#if phase === 'loading'}
        <p class="coding-artifact-note" role="status">Loading preview…</p>
      {:else if phase === 'error'}
        <p class="coding-artifact-note coding-artifact-error" role="alert">{errorMessage}</p>
        <div>
          <button class="btn btn--secondary btn--sm" type="button" onclick={() => void ensurePreview(true)}>
            Try again
          </button>
        </div>
      {:else if phase === 'ready' && previewUrl}
        <!--
          Generated HTML runs in the sandbox origin with no same-origin access:
          no allow-same-origin, no top navigation, no forms and no popups.
        -->
        <iframe
          class="coding-artifact-frame"
          data-preview-frame
          title={`Preview of ${artifact.title}`}
          src={previewUrl}
          sandbox="allow-scripts allow-pointer-lock"
          referrerpolicy="no-referrer"
          loading="lazy"
        ></iframe>
        <div class="coding-artifact-preview-actions">
          <a
            class="link-button"
            href={previewUrl}
            target="_blank"
            rel="noopener noreferrer"
          >
            Open in new tab
          </a>
          <button class="link-button" type="button" onclick={() => void ensurePreview(true)}>
            Reload preview
          </button>
        </div>
      {/if}
    </div>
  {/if}
</section>

<style>
  .coding-artifact {
    display: grid;
    gap: 10px;
    margin-top: 10px;
    border: 1px solid var(--border);
    border-radius: 12px;
    background: color-mix(in srgb, var(--surface) 78%, transparent);
    padding: 12px;
  }

  .coding-artifact-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }

  .coding-artifact-title {
    display: grid;
    gap: 3px;
    min-width: 0;
  }

  .coding-artifact-kicker {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--accent-text);
    font-size: var(--fs-md);
    font-weight: 650;
    letter-spacing: 0.02em;
    text-transform: uppercase;
  }

  .coding-artifact-title h3 {
    margin: 0;
    font-size: var(--fs-lg);
    overflow-wrap: anywhere;
  }

  .coding-artifact-workspace {
    margin: 0;
    color: var(--muted);
    font-size: var(--fs-md);
    overflow-wrap: anywhere;
  }

  .coding-artifact-size {
    color: var(--faint);
    font: var(--fs-md)/1.5 var(--font-mono);
    white-space: nowrap;
  }

  .coding-artifact-image {
    max-width: 100%;
    max-height: 320px;
    border: 1px solid var(--border);
    border-radius: 8px;
    object-fit: contain;
  }

  .coding-artifact-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }

  .coding-artifact-note {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    margin: 0;
    color: var(--faint);
    font-size: var(--fs-md);
    line-height: 1.45;
  }

  .coding-artifact-warning {
    color: var(--muted);
  }

  .coding-artifact-error {
    color: var(--danger-text, var(--muted));
  }

  .coding-artifact-preview {
    display: grid;
    gap: 8px;
  }

  .coding-artifact-frame {
    width: 100%;
    height: 360px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: #fff;
  }

  .coding-artifact-preview-actions {
    display: flex;
    gap: 12px;
  }
</style>
