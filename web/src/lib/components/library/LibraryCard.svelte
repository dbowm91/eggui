<script lang="ts">
  import {
    File,
    FileSpreadsheet,
    FileText,
    Image as ImageIcon,
    Presentation,
    Star
  } from '@lucide/svelte';
  import type { LibraryAsset } from '../../api';
  import { libraryAssetIsImage, libraryAssetMeta, libraryOriginLabel } from '../../library';

  type Props = {
    asset: LibraryAsset;
    busy?: boolean;
    /** Coding M004: the `?asset=` deep-link target is highlighted, not just selected. */
    focused?: boolean;
    onOpen: (asset: LibraryAsset) => void;
    onFavorite: (asset: LibraryAsset, favorite: boolean) => void;
  };

  let { asset, busy = false, focused = false, onOpen, onFavorite }: Props = $props();
</script>

<article
  class="library-card"
  class:is-trashed={Boolean(asset.deleted_at_ms)}
  class:is-focused={focused}
  data-library-asset-id={asset.id}
  data-focused={focused ? 'true' : undefined}
>
  <button
    class="library-card-open"
    type="button"
    aria-current={focused ? 'true' : undefined}
    onclick={() => onOpen(asset)}
  >
    <span class="sr-only">Open</span>
    <span class="library-card-preview">
      {#if libraryAssetIsImage(asset)}
        <img
          class="library-card-thumb"
          src="/api/v1/attachments/{encodeURIComponent(asset.attachment_id)}"
          alt={asset.name}
          loading="lazy"
          decoding="async"
        />
      {:else}
        <span class="library-card-file" aria-hidden="true">
          {#if asset.kind === 'pdf'}
            <FileText class="library-card-icon" />
          {:else if asset.kind === 'spreadsheet'}
            <FileSpreadsheet class="library-card-icon" />
          {:else if asset.kind === 'presentation'}
            <Presentation class="library-card-icon" />
          {:else if asset.kind === 'image'}
            <ImageIcon class="library-card-icon" />
          {:else}
            <File class="library-card-icon" />
          {/if}
        </span>
      {/if}
      <span class="library-origin-badge" class:is-generated={asset.origin === 'generated'}>
        {libraryOriginLabel(asset.origin)}
      </span>
    </span>
    <span class="library-card-copy">
      <span class="library-card-title">{asset.title}</span>
      <span class="library-card-meta">{libraryAssetMeta(asset)}</span>
    </span>
  </button>
  {#if !asset.deleted_at_ms}
    <button
      class="library-favorite"
      class:is-favorite={asset.favorite}
      type="button"
      aria-pressed={asset.favorite}
      aria-label={asset.favorite ? `Remove ${asset.title} from favorites` : `Favorite ${asset.title}`}
      title={asset.favorite ? 'Remove from favorites' : 'Add to favorites'}
      disabled={busy}
      onclick={() => onFavorite(asset, !asset.favorite)}
    >
      <Star class="icon-sm" aria-hidden="true" fill={asset.favorite ? 'currentColor' : 'none'} />
    </button>
  {/if}
</article>

<style>
  /* Coding M004: the deep-linked asset is visibly focused, not only selected. */
  .library-card.is-focused {
    border-color: var(--accent);
    background: color-mix(in srgb, var(--accent) 8%, var(--surface));
    box-shadow: 0 0 0 1px var(--accent);
  }
</style>
