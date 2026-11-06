<script lang="ts">
  import { Dialog } from 'bits-ui';
  import { Search, X } from '@lucide/svelte';
  import { app } from '../../app-state.svelte';
  import Button from '../ui/Button.svelte';
  import { withoutStyle } from '../ui/props';

  let inputEl = $state<HTMLInputElement | undefined>(undefined);

  $effect(() => {
    if (app.searchDialogOpen) {
      requestAnimationFrame(() => inputEl?.focus());
    }
  });
</script>

<Dialog.Root bind:open={app.searchDialogOpen} onOpenChange={(open) => { if (!open) app.closeSearchDialog(); }}>
  <Dialog.Overlay>
    {#snippet child({ props })}
      {@const overlayProps = withoutStyle(props)}
      <div {...overlayProps} class="dialog-overlay"></div>
    {/snippet}
  </Dialog.Overlay>
  <Dialog.Content preventScroll={false}>
    {#snippet child({ props })}
      {@const contentProps = withoutStyle(props)}
      <div {...contentProps} class="dialog-content dialog-content--wide">
        <div class="dialog-header">
          <div>
            <Dialog.Title class="dialog-title">Search messages</Dialog.Title>
            <Dialog.Description class="dialog-description">
              Search the local full-text index across conversations.
            </Dialog.Description>
          </div>
          <button class="btn btn--ghost btn--icon btn--sm" type="button" aria-label="Close search" onclick={() => app.closeSearchDialog()}>
            <X class="icon-sm" aria-hidden="true" />
          </button>
        </div>
        <div class="dialog-body">
          <form class="inline-actions" onsubmit={(event) => void app.searchHistory(event)}>
            <label class="sr-only" for="history-query">Search messages</label>
            <input
              id="history-query"
              class="input"
              bind:this={inputEl}
              bind:value={app.searchQuery}
              placeholder="Search local messages…"
            />
            <Button variant="primary" type="submit" disabled={!app.searchQuery.trim()}>Find</Button>
          </form>
          {#if app.searchError}
            <p class="alert alert--error" role="alert">{app.searchError}</p>
          {/if}
          <div class="search-results">
            {#each app.searchResults as result (result.message_id)}
              <button class="search-result" type="button" onclick={() => void app.openSearchResult(result)}>
                <strong>{result.conversation_title}</strong>
                <small>{result.branch_name} · {result.role}</small>
                <span>{result.snippet}</span>
              </button>
            {/each}
            {#if app.searchResults.length && app.searchHasMore}
              <Button variant="secondary" onclick={() => void app.moreSearchResults()}>More results</Button>
            {/if}
            {#if !app.searchResults.length && app.searchQuery.trim() && !app.searchError}
              <p class="hint">No matching messages in the current archive scope.</p>
            {/if}
          </div>
          <div class="inline-actions search-footer">
            <Button variant="ghost" size="sm" onclick={() => void app.repairSearchIndex()}>Rebuild search index</Button>
            <span class="hint"><Search class="icon-sm" aria-hidden="true" /> Search scans local message text only.</span>
          </div>
        </div>
      </div>
    {/snippet}
  </Dialog.Content>
</Dialog.Root>
