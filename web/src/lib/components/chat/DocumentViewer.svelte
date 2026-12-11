<script lang="ts">
  import { Dialog } from 'bits-ui';
  import { X } from '@lucide/svelte';
  import { untrack } from 'svelte';
  import { ApiRequestError, attachmentMeta, type AttachmentMeta } from '../../api';
  import { app } from '../../app-state.svelte';
  import { downloadUrl, viewerModeFor, viewerUrl } from '../../document-viewer';
  import { renderMarkdownDocument } from '../../markdown';
  import { withoutStyle } from '../ui/props';

  type ViewerStatus = 'idle' | 'loading' | 'success' | 'not_found' | 'not_viewable' | 'too_large' | 'network_error';

  const viewer = $derived(app.documentViewer);
  let status = $state<ViewerStatus>('idle');
  let meta = $state<AttachmentMeta | null>(null);
  let markdownHtml = $state('');
  let requestId = 0;
  let controller: AbortController | null = null;

  $effect(() => {
    const current = app.documentViewer;
    controller?.abort();
    controller = null;
    if (!current) {
      requestId += 1;
      untrack(() => {
        status = 'idle';
        meta = null;
        markdownHtml = '';
      });
      return;
    }

    const currentRequest = ++requestId;
    const requestController = new AbortController();
    controller = requestController;
    untrack(() => {
      status = 'loading';
      meta = null;
      markdownHtml = '';
    });
    void loadDocument(current, currentRequest, requestController.signal);
    return () => {
      requestController.abort();
      if (requestId === currentRequest) requestId += 1;
    };
  });

  async function loadDocument(
    current: NonNullable<typeof app.documentViewer>,
    currentRequest: number,
    signal: AbortSignal
  ) {
    const isCurrent = () => currentRequest === requestId && !signal.aborted;
    try {
      const attachment = await attachmentMeta(current.attachmentId);
      if (!isCurrent()) return;
      meta = attachment;

      if (attachment.kind === 'pdf') {
        status = 'success';
        return;
      }
      if (attachment.kind !== 'text' || viewerModeFor(attachment.name, attachment.media_type) !== 'markdown') {
        status = 'not_viewable';
        return;
      }

      const response = await fetch(viewerUrl(current.attachmentId), { signal });
      if (!isCurrent()) return;
      if (!response.ok) {
        status = response.status === 404
          ? 'not_found'
          : response.status === 415
            ? 'not_viewable'
            : response.status === 413
              ? 'too_large'
              : 'network_error';
        return;
      }
      const source = await response.text();
      if (!isCurrent()) return;
      markdownHtml = renderMarkdownDocument(source);
      status = 'success';
    } catch (cause) {
      if (!isCurrent()) return;
      status = cause instanceof ApiRequestError && cause.status === 404 ? 'not_found' : 'network_error';
    }
  }

  function statusMessage(value: ViewerStatus): string {
    switch (value) {
      case 'loading': return 'Loading preview…';
      case 'not_found': return 'This attachment could not be found.';
      case 'not_viewable': return 'This file can be downloaded but not previewed.';
      case 'too_large': return 'This file is too large to preview.';
      case 'network_error': return 'The preview could not be loaded.';
      default: return '';
    }
  }

  function formatSize(bytes: number | undefined): string {
    if (bytes === undefined || !Number.isFinite(bytes) || bytes < 0) return 'Size unavailable';
    if (bytes < 1024) return bytes + ' B';
    const units = ['KiB', 'MiB', 'GiB'];
    let value = bytes / 1024;
    let unit = units[0];
    for (let index = 1; value >= 1024 && index < units.length; index += 1) {
      value /= 1024;
      unit = units[index];
    }
    return value.toFixed(value >= 10 ? 0 : 1) + ' ' + unit;
  }
</script>

<Dialog.Root open={Boolean(viewer)} onOpenChange={open => { if (!open) app.closeDocumentViewer(); }}>
  <Dialog.Overlay>
    {#snippet child({ props })}
      {@const overlayProps = withoutStyle(props)}
      <div {...overlayProps} class="dialog-overlay"></div>
    {/snippet}
  </Dialog.Overlay>
  <Dialog.Content preventScroll={false} preventOverflowTextSelection={false}>
    {#snippet child({ props })}
      {@const contentProps = withoutStyle(props)}
      <div {...contentProps} class="dialog-content document-viewer-dialog" aria-labelledby="document-viewer-title">
        {#if viewer}
          <header class="document-viewer-header">
            <div class="document-viewer-heading">
              <Dialog.Title class="dialog-title document-viewer-title" id="document-viewer-title" title={viewer.name}>{viewer.name}</Dialog.Title>
              <Dialog.Description class="sr-only">Preview of the attached file. Download the original file from this panel.</Dialog.Description>
            </div>
            <Dialog.Close class="btn btn--ghost btn--icon btn--sm document-viewer-close" type="button" aria-label="Close document viewer">
              <X class="icon-sm" aria-hidden="true" />
            </Dialog.Close>
          </header>
          <div class="document-viewer-body {meta?.kind === 'pdf' && status === 'success' ? 'document-viewer-body--pdf' : ''}" aria-busy={status === 'loading'}>
            {#if status !== 'success'}
              <p class="document-viewer-state" role={status === 'loading' ? 'status' : 'alert'}>{statusMessage(status)}</p>
            {:else if meta?.kind === 'pdf'}
              <p class="document-viewer-hint">If the preview does not load, <a href={downloadUrl(viewer.attachmentId)} download={viewer.name}>download the file</a>.</p>
              <iframe class="document-viewer-frame" src={viewerUrl(viewer.attachmentId, viewer.page)} title={viewer.name}></iframe>
            {:else}
              <div class="markdown document-viewer-markdown">{@html markdownHtml}</div>
            {/if}
          </div>
          <footer class="document-viewer-footer">
            <span class="document-viewer-filename" title={viewer.name}>{viewer.name}</span>
            <span class="document-viewer-size">{formatSize(meta?.bytes)}</span>
            <a class="btn btn--secondary btn--sm document-viewer-download" href={downloadUrl(viewer.attachmentId)} download={viewer.name}>Download {viewer.name}</a>
          </footer>
        {/if}
      </div>
    {/snippet}
  </Dialog.Content>
</Dialog.Root>

<style>
  .document-viewer-dialog {
    display: flex;
    flex-direction: column;
    width: min(64rem, 90vw);
    max-width: 90vw;
    height: min(54rem, 90vh);
    max-height: 90vh;
    overflow: hidden;
    padding: 0;
  }
  .document-viewer-header { display: flex; align-items: center; justify-content: space-between; gap: 1rem; padding: 1rem 1.25rem; border-bottom: 1px solid var(--border); }
  .document-viewer-heading { min-width: 0; flex: 1 1 auto; }
  .document-viewer-title { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .document-viewer-close { flex: 0 0 32px; min-width: 32px; min-height: 32px; }
  .document-viewer-body { flex: 1 1 auto; min-height: 0; overflow: auto; padding: 1rem 1.25rem; }
  .document-viewer-body--pdf { display: flex; flex-direction: column; gap: .5rem; overflow: hidden; padding: .75rem 1.25rem 1.25rem; }
  .document-viewer-hint { flex: 0 0 auto; margin: 0; color: var(--muted); font-size: var(--fs-base); }
  .document-viewer-frame { display: block; flex: 1 1 auto; width: 100%; min-height: 0; border: 0; background: var(--surface); }
  .document-viewer-markdown { min-width: 0; overflow-wrap: anywhere; }
  .document-viewer-state { margin: 0; color: var(--muted); }
  .document-viewer-footer { display: flex; flex: 0 0 auto; align-items: center; gap: .75rem; padding: .75rem 1.25rem; border-top: 1px solid var(--border); }
  .document-viewer-filename { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .document-viewer-size { flex: 0 0 auto; color: var(--muted); font-size: var(--fs-base); }
  .document-viewer-download { flex: 0 0 auto; min-height: 24px; }
  @media (max-width: 38rem) {
    .document-viewer-footer { flex-wrap: wrap; }
    .document-viewer-download { margin-left: auto; }
  }
</style>
