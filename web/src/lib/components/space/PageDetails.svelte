<script lang="ts">
  import type { LibraryAsset } from '../../api';
  import { pageLineDiff, type PageChatSummary, type PageDetail, type PageRevision } from '../../space-api';
  import { pageAttachmentUrl } from '../../space-state.svelte';
  import Button from '../ui/Button.svelte';
  import PageWatches from './PageWatches.svelte';

  let {
    page,
    revisions,
    chats,
    libraryAssets,
    loadingRevisions,
    loadingChats,
    chatsError,
    creatingChat,
    onLoadRevisions,
    onLoadChats,
    onCreateChat,
    onOpenChat,
    onRestoreRevision,
    onRemoveAsset
  }: {
    page: PageDetail | null;
    revisions: PageRevision[];
    chats: PageChatSummary[];
    libraryAssets: LibraryAsset[];
    loadingRevisions: boolean;
    loadingChats: boolean;
    chatsError: string;
    creatingChat: boolean;
    onLoadRevisions: () => void;
    onLoadChats: () => void;
    onCreateChat: () => void;
    onOpenChat: (conversationId: string) => void;
    onRestoreRevision: (revision: number) => void;
    onRemoveAsset: (attachmentId: string) => void;
  } = $props();


  let selectedRevisionNumber = $state<number | null>(null);
  let selectedPageId = $state<string | null>(null);

  $effect(() => {
    const id = page?.id ?? null;
    if (id !== selectedPageId) {
      selectedPageId = id;
      selectedRevisionNumber = null;
    }
  });

  const selectedRevision = $derived(
    revisions.find(revision => revision.revision === selectedRevisionNumber) ?? null
  );
  const previousRevision = $derived(
    selectedRevision
      ? revisions.reduce<PageRevision | null>((closest, revision) =>
          revision.revision < selectedRevision.revision && (!closest || revision.revision > closest.revision)
            ? revision
            : closest, null)
      : null
  );
  const selectedDiff = $derived(
    selectedRevision && previousRevision
      ? pageLineDiff(previousRevision.body_md, selectedRevision.body_md)
      : null
  );

  function libraryAsset(attachmentId: string): LibraryAsset | undefined {
    return libraryAssets.find(asset => asset.attachment_id === attachmentId);
  }

  function assetName(asset: PageDetail['assets'][number]): string {
    return asset.name ?? libraryAsset(asset.attachment_id)?.name ?? asset.attachment_id;
  }

  function assetMediaType(asset: PageDetail['assets'][number]): string {
    return asset.media_type ?? libraryAsset(asset.attachment_id)?.media_type ?? '';
  }

  function isRaster(mediaType: string): boolean {
    return /^image\/(?:png|jpeg|gif|webp|avif)$/i.test(mediaType);
  }

</script>

<div class="space-details-sections">
  {#if page}
    <section aria-labelledby="space-page-info-title">
      <h2 id="space-page-info-title">Details</h2>
      <dl>
        <dt>Revision</dt><dd>{page.revision}</dd>
        <dt>Created</dt><dd>{new Date(page.created_at_ms).toLocaleDateString()}</dd>
        <dt>Updated</dt><dd>{new Date(page.updated_at_ms).toLocaleDateString()}</dd>
        {#if page.path.length}
          <dt>Location</dt><dd>{page.path.map(item => item.title).join(' / ')}</dd>
        {/if}
      </dl>
    </section>
    <section aria-labelledby="space-page-chats-title">
      <div class="space-detail-heading">
        <h2 id="space-page-chats-title">Chats ({chats.length})</h2>
        <Button variant="ghost" size="sm" disabled={loadingChats} onclick={onLoadChats}>{loadingChats ? 'Loading…' : 'Refresh'}</Button>
      </div>
      <Button variant="secondary" size="sm" disabled={creatingChat} onclick={onCreateChat}>{creatingChat ? 'Creating…' : 'Ask about this page'}</Button>
      {#if loadingChats}
        <p class="space-muted" role="status">Loading chats…</p>
      {:else if chatsError}
        <p class="space-chat-error" role="alert">{chatsError}</p>
      {:else if chats.length}
        <ul class="space-chat-list">
          {#each chats as chat (chat.id)}
            <li>
              <button class="space-chat-link" type="button" onclick={() => onOpenChat(chat.id)}>{chat.title || 'Untitled chat'}</button>
              <small>Updated {new Date(chat.updated_at_ms).toLocaleString()}</small>
            </li>
          {/each}
        </ul>
      {:else}
        <p class="space-muted">No chats for this page yet</p>
      {/if}
    </section>
    <section aria-labelledby="space-assets-title">
      <h2 id="space-assets-title">Files ({page.assets.length})</h2>
      {#if page.assets.length}
        <ul class="space-asset-list">
          {#each page.assets as asset (asset.attachment_id)}
            {@const name = assetName(asset)}
            {@const mediaType = assetMediaType(asset)}
            {@const href = pageAttachmentUrl(asset.attachment_id)}
            <li class="space-asset-row">
              {#if href && isRaster(mediaType)}
                <img src={href} alt={name} loading="lazy" />
              {:else}
                <span class="space-asset-icon" aria-hidden="true">{mediaType.startsWith('application/pdf') ? 'PDF' : 'FILE'}</span>
              {/if}
              <div class="space-asset-copy">
                {#if href}<a href={href} title={name}>{name}</a>{:else}<span>{name}</span>{/if}
                {#if asset.caption}<small>{asset.caption}</small>{/if}
              </div>
              <button type="button" class="space-asset-remove" aria-label={'Remove ' + name} onclick={() => onRemoveAsset(asset.attachment_id)}>×</button>
            </li>
          {/each}
        </ul>
      {:else}
        <p class="space-muted">No files referenced.</p>
      {/if}
    </section>
    <PageWatches pageId={page.id} />
    <section aria-labelledby="space-revisions-title">
      <div class="space-detail-heading">
        <h2 id="space-revisions-title">Revisions</h2>
        <Button variant="ghost" size="sm" disabled={loadingRevisions} onclick={onLoadRevisions}>{loadingRevisions ? 'Loading…' : 'Refresh'}</Button>
      </div>
      {#if loadingRevisions}
        <p class="space-muted" role="status">Loading revisions…</p>
      {:else if revisions.length}
        <ol class="space-revision-list">
          {#each revisions as revision (revision.page_id + ':' + revision.revision)}
            <li>
              <div class="space-revision-copy">
                <span>Revision {revision.revision}{#if revision.revision === page.revision} <span class="space-muted">Current</span>{/if}</span>
                <small>{new Date(revision.created_at_ms).toLocaleString()}</small>
                {#if revision.author_kind === 'agent'}<span class="badge space-agent-badge">agent</span>{/if}
                {#if revision.author_kind === 'bot'}<span class="badge space-bot-badge">bot</span>{/if}
                {#if revision.author_kind === 'bot' && revision.author_id}<code class="space-run-id">Bot {revision.author_id}</code>{/if}
                {#if revision.source_run_id}<code class="space-run-id">Run {revision.source_run_id}</code>{/if}
                {#if revision.note}<small class="space-revision-note">{revision.note}</small>{/if}
              </div>
              <div class="space-revision-actions">
                <button class="space-diff-select" type="button" aria-pressed={selectedRevisionNumber === revision.revision} aria-label={'Show diff for revision ' + revision.revision} onclick={() => (selectedRevisionNumber = revision.revision)}>Diff</button>
                {#if revision.revision !== page.revision}
                  <Button variant="ghost" size="sm" onclick={() => onRestoreRevision(revision.revision)}>Restore</Button>
                {/if}
              </div>
            </li>
          {/each}
        </ol>
        {#if selectedRevision}
          <section class="space-revision-diff" aria-label={'Diff for revision ' + selectedRevision.revision}>
            <h3>Revision {selectedRevision.revision} compared with previous</h3>
            {#if !previousRevision}
              <p class="space-muted">No previous revision to compare.</p>
            {:else if selectedDiff}
              {#if selectedDiff.beforeCut}<p class="space-diff-cut" role="note">Previous revision body was cut at 128 KiB for diffing.</p>{/if}
              {#if selectedDiff.afterCut}<p class="space-diff-cut" role="note">Revision {selectedRevision.revision} body was cut at 128 KiB for diffing.</p>{/if}
              {#if selectedDiff.outputCapped}<p class="space-diff-cut" role="note">Diff output was capped at 2,000 changed lines for performance.</p>{/if}
              {#if selectedDiff.lines.length}
                <ul class="space-diff-lines" aria-label="Revision diff">
                  {#each selectedDiff.lines as line, index (line.kind + '-' + index)}
                    <li class={'space-diff-line space-diff-line--' + line.kind}>
                      <span class="space-diff-kind">{line.kind === 'added' ? 'Added' : 'Removed'}</span>
                      <code>{line.text || ' '}</code>
                    </li>
                  {/each}
                </ul>
              {:else}
                <p class="space-muted">No line changes.</p>
              {/if}
            {/if}
          </section>
        {/if}
      {:else}
        <p class="space-muted">Load revision history.</p>
      {/if}
    </section>
  {:else}
    <p class="space-muted">Select a page to see its details.</p>
  {/if}
</div>

<style>
  .space-details-sections { min-width: 0; min-height: 0; }
  .space-details-sections section + section { margin-top: 1.25rem; padding-top: 1rem; border-top: 1px solid var(--border, rgba(127,127,127,.22)); }
  .space-details-sections h2 { margin: 0 0 .5rem; font-size: var(--fs-base); }
  .space-details-sections h3 { margin: .6rem 0 .35rem; font-size: var(--fs-md); }
  .space-details-sections dl { display: grid; grid-template-columns: 1fr auto; gap: .3rem .6rem; font-size: var(--fs-md); }
  .space-details-sections dt, .space-muted { color: var(--text-muted, #888); }
  .space-details-sections dd { margin: 0; text-align: right; overflow-wrap: anywhere; }
  .space-asset-list, .space-revision-list, .space-chat-list { display: grid; gap: .55rem; margin: .5rem 0 0; padding: 0; list-style: none; }
  .space-asset-row { display: flex; align-items: center; gap: .5rem; min-width: 0; }
  .space-asset-row img, .space-asset-icon { width: 2.5rem; height: 2.5rem; object-fit: cover; border-radius: .35rem; background: var(--surface-hover, rgba(127,127,127,.12)); }
  .space-asset-icon { display: grid; place-items: center; flex: 0 0 2.5rem; font-size: var(--fs-md); color: var(--text-muted, #888); }
  .space-asset-copy { display: grid; min-width: 0; flex: 1; font-size: var(--fs-md); }
  .space-asset-copy a, .space-asset-copy span { overflow: hidden; color: inherit; text-overflow: ellipsis; white-space: nowrap; }
  .space-asset-copy small { color: var(--text-muted, #888); overflow: hidden; text-overflow: ellipsis; }
  .space-asset-remove { border: 0; padding: .25rem; color: var(--text-muted, #888); background: transparent; cursor: pointer; }
  .space-detail-heading { display: flex; align-items: center; justify-content: space-between; }
  .space-chat-list li { display: grid; gap: .15rem; min-width: 0; font-size: var(--fs-md); }
  .space-chat-list small { color: var(--text-muted, #888); }
  .space-chat-link { overflow: hidden; border: 0; padding: 0; color: inherit; background: transparent; text-align: left; text-overflow: ellipsis; white-space: nowrap; cursor: pointer; }
  .space-chat-link:hover, .space-chat-link:focus-visible { text-decoration: underline; }
  .space-chat-error, .space-diff-cut { color: var(--danger, #b33); font-size: var(--fs-md); }
  .space-revision-list li { display: flex; justify-content: space-between; gap: .4rem; align-items: center; font-size: var(--fs-md); }
  .space-revision-copy { display: flex; flex-wrap: wrap; align-items: center; gap: .2rem .35rem; min-width: 0; }
  .space-revision-copy small { width: 100%; color: var(--text-muted, #888); }
  .space-revision-copy .space-revision-note { color: var(--text, inherit); }
  .space-agent-badge { font-size: var(--fs-md); }
  .space-bot-badge { font-size: var(--fs-md); }
  .space-run-id { max-width: 100%; overflow-wrap: anywhere; font-size: var(--fs-md); }
  .space-revision-actions { display: flex; align-items: center; gap: .25rem; }
  .space-diff-select { border: 1px solid var(--border, rgba(127,127,127,.3)); border-radius: .35rem; padding: .25rem .4rem; color: inherit; background: transparent; cursor: pointer; }
  .space-diff-select[aria-pressed="true"] { background: var(--surface-hover, rgba(127,127,127,.15)); }
  .space-revision-diff { margin-top: .7rem; }
  .space-diff-lines { display: grid; gap: .15rem; margin: 0; padding: 0; list-style: none; }
  .space-diff-line { display: grid; grid-template-columns: 4.5rem minmax(0, 1fr); gap: .4rem; padding: .15rem .3rem; overflow-wrap: anywhere; }
  .space-diff-line code { white-space: pre-wrap; }
  .space-diff-kind { font-size: var(--fs-md); font-weight: 650; }
  .space-diff-line--added { background: color-mix(in srgb, #268b48 12%, transparent); }
  .space-diff-line--removed { background: color-mix(in srgb, #c43e3e 12%, transparent); text-decoration: line-through; }
  .space-diff-line--added .space-diff-kind { color: #268b48; }
  .space-diff-line--removed .space-diff-kind { color: #c43e3e; }
</style>
