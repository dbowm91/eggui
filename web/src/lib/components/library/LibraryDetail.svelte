<script lang="ts">
  import { Dialog } from 'bits-ui';
  import {
    ArrowUpRight,
    Download,
    File,
    FileSpreadsheet,
    FileText,
    MessageSquarePlus,
    Presentation,
    RotateCcw,
    Star,
    Trash2,
    X
  } from '@lucide/svelte';
  import type { LibraryAsset } from '../../api';
  import {
    libraryAssetIsImage,
    libraryKindLabel,
    libraryOriginLabel,
    librarySavedLabel,
    librarySourceChatState
  } from '../../library';
  import { formatBytes } from '../../format';
  import Button from '../ui/Button.svelte';
  import { withoutStyle } from '../ui/props';

  type Props = {
    asset: LibraryAsset;
    busy?: boolean;
    onClose: () => void;
    onUseInChat: (asset: LibraryAsset) => void;
    onFavorite: (asset: LibraryAsset, favorite: boolean) => void;
    onTrash: (asset: LibraryAsset) => void;
    onRestore: (asset: LibraryAsset) => void;
    onPurge: (asset: LibraryAsset) => void;
  };

  let {
    asset,
    busy = false,
    onClose,
    onUseInChat,
    onFavorite,
    onTrash,
    onRestore,
    onPurge
  }: Props = $props();

  const titleId = $derived(`library-detail-title-${asset.id}`);
  const sourceChatState = $derived(librarySourceChatState(asset));
</script>

<Dialog.Root open onOpenChange={value => { if (!value) onClose(); }}>
  <Dialog.Overlay>
    {#snippet child({ props })}
      {@const overlayProps = withoutStyle(props)}
      <div {...overlayProps} class="dialog-overlay"></div>
    {/snippet}
  </Dialog.Overlay>
  <Dialog.Content preventScroll={false} preventOverflowTextSelection={false}>
    {#snippet child({ props })}
      {@const contentProps = withoutStyle(props)}
      <div {...contentProps} class="library-detail" aria-labelledby={titleId}>
        <div class="library-detail-header">
          <div>
            <p class="eyebrow">{libraryOriginLabel(asset.origin)} · {libraryKindLabel(asset.kind)}</p>
            <Dialog.Title class="library-detail-title" id={titleId}>{asset.title}</Dialog.Title>
            <Dialog.Description class="library-detail-filename">{asset.name}</Dialog.Description>
          </div>
          <button class="btn btn--ghost btn--icon btn--sm" type="button" aria-label="Close details" onclick={onClose}>
            <X class="icon-sm" aria-hidden="true" />
          </button>
        </div>

        <div class="library-detail-preview">
          {#if libraryAssetIsImage(asset)}
            <img
              src="/api/v1/attachments/{encodeURIComponent(asset.attachment_id)}"
              alt={asset.name}
              class="library-detail-thumb"
            />
          {:else}
            <span class="library-detail-file" aria-hidden="true">
              {#if asset.kind === 'pdf'}
                <FileText class="library-detail-icon" />
              {:else if asset.kind === 'spreadsheet'}
                <FileSpreadsheet class="library-detail-icon" />
              {:else if asset.kind === 'presentation'}
                <Presentation class="library-detail-icon" />
              {:else}
                <File class="library-detail-icon" />
              {/if}
            </span>
          {/if}
        </div>

        <dl class="library-detail-meta">
          <div><dt>File type</dt><dd>{libraryKindLabel(asset.kind)} · {asset.media_type}</dd></div>
          <div><dt>Size</dt><dd>{formatBytes(asset.bytes)}</dd></div>
          <div><dt>Saved</dt><dd>{librarySavedLabel(asset)}</dd></div>
          <div>
            <dt>Source chat</dt>
            <dd>
              {#if sourceChatState === 'linked'}
                <a class="link-button" href="#/chat/{encodeURIComponent(asset.source_conversation_id!)}">
                  {asset.source_conversation_title || 'Open source chat'}
                  <ArrowUpRight class="icon-sm" aria-hidden="true" />
                </a>
              {:else if sourceChatState === 'deleted'}
                <span>Source chat deleted</span>
              {:else}
                <span>Not from a chat</span>
              {/if}
            </dd>
          </div>
          {#if asset.deleted_at_ms}
            <div><dt>Status</dt><dd>In trash</dd></div>
          {/if}
        </dl>

        <div class="library-detail-actions">
          <a
            class="btn btn--secondary btn--sm"
            href="/api/v1/attachments/{encodeURIComponent(asset.attachment_id)}"
            download={asset.name}
          >
            <Download class="icon-sm" aria-hidden="true" /> Download
          </a>
          {#if !asset.deleted_at_ms}
            <Button variant="secondary" size="sm" onclick={() => onUseInChat(asset)}>
              <MessageSquarePlus class="icon-sm" aria-hidden="true" /> Use in chat
            </Button>
            <Button
              variant="ghost"
              size="sm"
              disabled={busy}
              onclick={() => onFavorite(asset, !asset.favorite)}
            >
              <Star class="icon-sm" aria-hidden="true" fill={asset.favorite ? 'currentColor' : 'none'} />
              {asset.favorite ? 'Unfavorite' : 'Favorite'}
            </Button>
            <Button variant="danger" size="sm" disabled={busy} onclick={() => onTrash(asset)}>
              <Trash2 class="icon-sm" aria-hidden="true" /> Move to trash
            </Button>
          {:else}
            <Button variant="secondary" size="sm" disabled={busy} onclick={() => onRestore(asset)}>
              <RotateCcw class="icon-sm" aria-hidden="true" /> Restore
            </Button>
            <Button variant="danger" size="sm" disabled={busy} onclick={() => onPurge(asset)}>
              <Trash2 class="icon-sm" aria-hidden="true" /> Delete forever
            </Button>
          {/if}
        </div>
        <p class="hint library-detail-note">
          {#if asset.deleted_at_ms}
            Trashed files stay in storage for 30 days, then are deleted automatically. Deleting forever never breaks a chat that still uses the file.
          {:else}
            This file is saved in Library. Deleting the chat it came from does not delete it.
          {/if}
        </p>
      </div>
    {/snippet}
  </Dialog.Content>
</Dialog.Root>
