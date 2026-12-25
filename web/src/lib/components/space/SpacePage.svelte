<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { Ellipsis, FileText, MessageSquare, Plus, Square, Volume2 } from '@lucide/svelte';
  import { DropdownMenu } from 'bits-ui';
  import type { LibraryAsset } from '../../api';
  import { pageSpeechText } from '../../read-aloud';
  import { readAloud } from '../../read-aloud.svelte';
  import { router } from '../../router.svelte';
  import { libraryState } from '../../library-state.svelte';
  import { spaceState, pageAttachmentUrl } from '../../space-state.svelte';
  import { createPageChat, listPageChats, refreshOutcomeLabel, type PageSummary } from '../../space-api';
  import { app } from '../../app-state.svelte';
  import { confirmDialog } from '../../confirm.svelte';
  import type { PageAssetReference } from './page-insert-content';
  import LibraryPage from '../library/LibraryPage.svelte';
  import Button from '../ui/Button.svelte';
  import PageTree from './PageTree.svelte';
  import PageEditor from './PageEditor.svelte';
  import PageDetails from './PageDetails.svelte';
  import PageSources from './PageSources.svelte';
  import PageProposalInbox from './PageProposalInbox.svelte';
  import PageRefreshControls from './PageRefreshControls.svelte';
  import PageListDialog from './PageListDialog.svelte';
  import PageAgentPane from './PageAgentPane.svelte';

  let {
    view = 'pages',
    pageId = null,
    assetId = null,
    conversationId = null
  }: { view?: 'pages' | 'files'; pageId?: string | null; assetId?: string | null; conversationId?: string | null } = $props();

  let filePickerOpen = $state(false);
  let moveOpen = $state(false);
  let moveTarget = $state('');
  let showArchived = $state(false);
  let actionError = $state('');
  let creatingPageChat = $state(false);
  let creatingPage = $state(false);
  let pageListOpen = $state(false);
  // The agent pane beside the page.
  let paneOpen = $state(false);
  // The page actions live in one menu, so the toolbar stays a toolbar.
  let moreOpen = $state(false);
  // The page details are closed until the owner asks for them.
  let detailsOpen = $state(false);
  /** The page the drawer holds, so it closes when the owner opens another. */
  let detailsPageId = '';
  let paneInstruction = $state('');
  let agentTrigger = $state<HTMLButtonElement | null>(null);

  onMount(() => {
    void spaceState.loadPages();
    // Re-entering a page can follow an agent write that landed while the
    // owner was elsewhere, so the head is re-read unless the owner still has
    // unsaved changes that would be lost with it.
    if (view === 'pages' && pageId) void spaceState.openPage(pageId, false, !spaceState.dirty);
  });

  $effect(() => {
    // The insert menu offers the Library assets, so the list is loaded once a
    // page is open. A failed load waits for the picker to retry it instead of
    // spinning this effect.
    if (
      !spaceState.current ||
      libraryState.assets.length ||
      libraryState.loading ||
      libraryState.error
    ) return;
    void libraryState.load();
  });

  // The drawer holds the details of the page that is open, so it
  // closes when the owner opens another page. A drawer left open over the
  // next page would cover it and show the wrong page.
  $effect(() => {
    const id = pageId ?? '';
    if (id === detailsPageId) return;
    detailsPageId = id;
    detailsOpen = false;
  });

  $effect(() => {
    const nextView = view;
    const nextPageId = pageId;
    // A create drives the page itself. Without this guard the route still
    // names the previous page while the new one is opening, and the effect
    // would send the editor back to the page that was just replaced.
    if (creatingPage) return;
    if (nextView === 'pages' && nextPageId !== spaceState.current?.id) {
      void spaceState.openPage(nextPageId).then(result => {
        // A superseded open was replaced by a newer one that owns the state,
        // so only a real failure falls back to the page that is open.
        if (result === 'failed' && spaceState.current) {
          const previous = spaceState.current.id;
          router.navigate('/space/pages/' + encodeURIComponent(previous));
        }
      });
    }
  });

  // Read aloud is manual only and keyed to the open page. Leaving or switching
  // the page stops and releases the transient audio.
  const speechOwner = $derived(`page:${spaceState.current?.id ?? ''}`);
  const speechActive = $derived(Boolean(spaceState.current) && readAloud.isActive(speechOwner));
  const speechLoading = $derived(Boolean(spaceState.current) && readAloud.isLoading(speechOwner));
  const speechError = $derived(spaceState.current ? readAloud.errorFor(speechOwner) : '');

  $effect(() => {
    const owner = speechOwner;
    const hasPage = Boolean(spaceState.current);
    return () => {
      if (hasPage) readAloud.stopOwner(owner);
    };
  });

  function toggleReadAloud() {
    if (!spaceState.current) return;
    void readAloud.toggle(speechOwner, pageSpeechText(spaceState.draftTitle, spaceState.draftBody));
  }

  // The page watches its own head while it is visible.
  //
  // A write that lands beside the page is picked up within one interval, and
  // a dirty draft takes an append-only write as a merge. A poll that fails
  // clears nothing and records nothing.
  const watchedPageId = $derived(spaceState.current?.id ?? null);

  $effect(() => {
    const id = watchedPageId;
    if (view !== 'pages' || !id) return;
    let cancelled = false;
    let inFlight = false;
    const read = async () => {
      if (cancelled || inFlight || document.hidden) return;
      inFlight = true;
      try {
        await spaceState.pollHead();
      } finally {
        inFlight = false;
      }
    };
    const timer = setInterval(() => void read(), 4000);
    const onVisibility = () => {
      if (!document.hidden) void read();
    };
    document.addEventListener('visibilitychange', onVisibility);
    return () => {
      cancelled = true;
      clearInterval(timer);
      document.removeEventListener('visibilitychange', onVisibility);
    };
  });

  /** Open the pane and remember the control that opened it. */
  function openPane(trigger: HTMLButtonElement | null): void {
    if (!spaceState.current) return;
    agentTrigger = trigger;
    paneInstruction = '';
    paneOpen = true;
  }

  /** Close the pane and give the focus back to its trigger. */
  function closePane(): void {
    paneOpen = false;
    void tick().then(() => {
      if (agentTrigger?.isConnected) agentTrigger.focus();
    });
  }

  /** Open the pane when it is closed, close it when it is open. */
  function togglePane(trigger: HTMLButtonElement | null): void {
    if (paneOpen) {
      closePane();
      return;
    }
    openPane(trigger);
  }

  /**
   * Ask for a change to one section.
   *
   * The instruction names the section and asks for a proposal, so the run
   * lands in the proposal inbox instead of writing the page head.
   */
  function askForChange(section: string, trigger?: HTMLElement | null): void {
    if (!spaceState.current) return;
    // The section handle is the control that opened the pane, so it gets the
    // focus back when the pane closes.
    agentTrigger = (trigger as HTMLButtonElement | null) ?? null;
    paneOpen = true;
    paneInstruction = 'Ask for a change to the section "' + section + '". Propose the revised section and do not write the page head.';
  }

  async function confirmDiscard(): Promise<boolean> {
    if (!spaceState.confirmLeave()) return false;
    if (spaceState.dirty) await spaceState.reloadCurrent();
    return true;
  }

  function focusTreeItem(id: string | null) {
    // The tree re-renders asynchronously after a create, a move or an archive,
    // so the row may not exist on the first frame. Keep looking for a moment
    // and only then fall back to the tree itself.
    const deadline = Date.now() + 1000;
    const attempt = () => {
      // The phone sheet holds a second tree, so only the visible one is
      // worth focusing. A hidden row would swallow the focus.
      const items = Array.from(document.querySelectorAll<HTMLButtonElement>('.space-tree-item[data-page-id]'))
        .filter(item => item.getClientRects().length > 0);
      const target = id ? items.find(item => item.dataset.pageId === id) : undefined;
      if (target) {
        target.focus();
        return;
      }
      const tree = Array.from(document.querySelectorAll<HTMLElement>('[role="tree"]'))
        .find(element => element.getClientRects().length > 0);
      if (tree) {
        if (id && Date.now() < deadline) {
          requestAnimationFrame(attempt);
          return;
        }
        tree.tabIndex = -1;
        tree.focus();
        return;
      }
      // The list is drawn asynchronously after an archive, so a focus that
      // arrived before the list keeps looking for it instead of landing on a
      // surface the owner no longer sees.
      if (Date.now() < deadline) {
        requestAnimationFrame(attempt);
        return;
      }
      // On a phone the tree is not on the page, so the focus belongs
      // to the page itself: its title, or the control that opens the page
      // list when no page is open.
      const title = document.querySelector<HTMLTextAreaElement>('#space-page-title');
      if (title) {
        title.focus();
        return;
      }
      document.querySelector<HTMLElement>('.space-pages-trigger')?.focus();
    };
    requestAnimationFrame(attempt);
  }

  async function selectPage(id: string, source: 'tree' | 'sheet' = 'tree') {
    if (!(await confirmDiscard())) return;
    router.navigate('/space/pages/' + encodeURIComponent(id));
    if (source === 'sheet') {
      // The sheet closes and hands the focus back to its trigger. The inline
      // tree is not part of the phone layout, so there is no row to focus.
      pageListOpen = false;
      return;
    }
    await tick();
    focusTreeItem(id);
  }

  async function createPage(parentId: string | null = null) {
    if (creatingPage) return;
    // The editor is closed for the whole transition: text the owner types
    // while the page is being created would otherwise land on the page that
    // is about to be replaced, and would be lost with it.
    creatingPage = true;
    try {
      if (!(await confirmDiscard())) return;
      const page = await spaceState.create('Untitled page', parentId);
      if (!page) return;
      router.navigate('/space/pages/' + encodeURIComponent(page.id));
      await tick();
      focusTreeItem(page.id);
    } finally {
      creatingPage = false;
    }
  }

  async function moveCurrent() {
    // The page in the URL is the one the owner is looking at. The toolbar
    // must not act on the page that was open a moment ago, because the head
    // of a page the owner has just clicked in the tree is still on its way.
    const id = pageId;
    if (!id) return;
    if (!(await confirmDiscard())) return;
    const head = await spaceState.ensureCurrent(id);
    if (!head) return;
    const moved = await spaceState.move(id, moveTarget || null, head.revision);
    moveOpen = false;
    if (moved) {
      await tick();
      focusTreeItem(id);
    }
  }

  async function archiveCurrent() {
    // The page in the URL is the one the owner is looking at.
    const id = pageId;
    if (!id) return;
    if (!(await confirmDialog.ask({
      title: 'Archive page?',
      message: 'Archive this page and all of its subpages?',
      confirmLabel: 'Archive page',
      danger: true
    }))) return;
    const head = await spaceState.ensureCurrent(id);
    if (!head) return;
    const parentId = head.parent_id;
    if (await spaceState.archive(id)) {
      router.navigate(parentId ? '/space/pages/' + encodeURIComponent(parentId) : '/space/pages');
      await tick();
      focusTreeItem(parentId);
    }
  }

  async function openRevisions() {
    detailsOpen = true;
    await tick();
    await spaceState.loadRevisions();
  }

  async function openFilePicker() {
    filePickerOpen = !filePickerOpen;
    if (filePickerOpen) await libraryState.load();
  }

  async function insertFile(asset: LibraryAsset) {
    const href = pageAttachmentUrl(asset.attachment_id);
    if (!href) {
      actionError = 'This Library item does not have a valid attachment id.';
      return;
    }
    const inserted = await spaceState.addAssetReference({
      attachment_id: asset.attachment_id,
      name: asset.name,
      media_type: asset.media_type
    });
    if (inserted) {
      filePickerOpen = false;
      actionError = '';
    } else actionError = spaceState.error;
  }

  async function exportPage() {
    try {
      const markdown = await spaceState.exportMarkdown();
      const url = URL.createObjectURL(new Blob([markdown], { type: 'text/markdown;charset=utf-8' }));
      const link = document.createElement('a');
      link.href = url;
      link.download = 'page-export.md';
      link.click();
      URL.revokeObjectURL(url);
      actionError = '';
    } catch (cause) {
      actionError = cause instanceof Error ? cause.message : 'The page could not be exported.';
    }
  }

  async function restoreRevision(revision: number) {
    if (!await confirmDiscard()) return;
    await spaceState.restoreRevision(revision);
  }

  async function reloadAppliedProposal() {
    if (!spaceState.confirmLeave()) return;
    await spaceState.reloadCurrent();
  }


  async function askAboutPage() {
    const page = spaceState.current;
    if (!page || creatingPageChat) return;
    creatingPageChat = true;
    actionError = '';
    try {
      const chat = await createPageChat(page.id);
      router.navigate('/chat/' + encodeURIComponent(chat.id));
    } catch (cause) {
      actionError = cause instanceof Error ? cause.message : 'A chat for this page could not be created.';
    } finally {
      creatingPageChat = false;
    }
  }

  /**
   * A prompt card opens the page chat with the prompt text.
   *
   * The draft is owned by the chat before the conversation loads, or the load
   * would replace it with an empty draft.
   */
  async function chatAboutPrompt(promptText: string): Promise<void> {
    const page = spaceState.current;
    if (!page || creatingPageChat) return;
    creatingPageChat = true;
    actionError = '';
    try {
      const chats = await listPageChats(page.id);
      const chat = chats.length ? chats[0] : await createPageChat(page.id);
      app.draftOwnerId = chat.id;
      app.messageDraft = promptText;
      await app.selectConversation(chat.id);
      router.navigate('/chat/' + encodeURIComponent(chat.id));
    } catch (cause) {
      actionError = cause instanceof Error ? cause.message : 'A chat for this page could not be opened.';
    } finally {
      creatingPageChat = false;
    }
  }

  /** The reference lands before any Markdown line points at it. */
  async function createAssetReference(reference: PageAssetReference): Promise<boolean> {
    const created = await spaceState.createAssetReference({
      attachment_id: reference.attachment_id,
      name: reference.name,
      media_type: reference.media_type
    });
    return created !== null;
  }

  /** Check or uncheck one checklist item of the saved page. */
  async function toggleChecklist(line: number, checked: boolean, expectText: string): Promise<boolean> {
    return spaceState.toggleChecklist(line, checked, expectText);
  }

  function openPageChat(conversationId: string) {
    router.navigate('/chat/' + encodeURIComponent(conversationId));
  }

  async function copyDraft() {
    try {
      await navigator.clipboard.writeText(spaceState.draftTitle + '\n\n' + spaceState.draftBody);
      actionError = 'Draft copied to clipboard.';
    } catch {
      actionError = 'Clipboard access is unavailable. Select and copy the draft manually.';
    }
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 's' && view === 'pages') {
      event.preventDefault();
      void spaceState.save();
    }
  }

  function guardUnload(event: BeforeUnloadEvent) {
    if (!spaceState.dirty) return;
    event.preventDefault();
    event.returnValue = '';
  }

  function changeView(next: 'pages' | 'files') {
    if (view === next) return;
    void confirmDiscard().then(allowed => {
      if (!allowed) return;
      const path = next === 'pages'
        ? '/space/pages' + (pageId ? '/' + encodeURIComponent(pageId) : '')
        : assetId ? '/space/files?asset=' + encodeURIComponent(assetId) : '/space/files';
      router.navigate(path);
    });
  }

  function isDescendantTarget(candidate: PageSummary): boolean {
    let parentId: string | null = candidate.id;
    while (parentId) {
      if (parentId === spaceState.current?.id) return true;
      parentId = spaceState.pages.find(page => page.id === parentId)?.parent_id ?? null;
    }
    return false;
  }

  function onRename() {
    document.querySelector<HTMLTextAreaElement>('#space-page-title')?.focus();
    document.querySelector<HTMLTextAreaElement>('#space-page-title')?.select();
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} onbeforeunload={guardUnload} />

<section class="space-page" class:no-page-open={!spaceState.current} aria-label="Space">
  <header class="space-page-header">
    <div class="space-page-heading">
      <p class="space-eyebrow">Your local workspace</p>
      <h1>Space</h1>
      {#if view === 'pages' && spaceState.current}
        <p class="space-refresh-summary">Last refreshed: {spaceState.current.last_refresh_at_ms === null ? 'Never' : new Date(spaceState.current.last_refresh_at_ms).toLocaleString()} · Last outcome: {refreshOutcomeLabel(spaceState.current)}</p>
      {/if}
    </div>
    <div class="space-view-switch" role="tablist" aria-label="Space views">
      <button type="button" role="tab" aria-selected={view === 'pages'} onclick={() => changeView('pages')}>Pages</button>
      <button type="button" role="tab" aria-selected={view === 'files'} onclick={() => changeView('files')}>Files</button>
    </div>
    <!-- The page list, the views and the page actions are one bar
         on a phone. They are three rows of chrome above the document, and the
         document is what the owner came for. -->
    {#if view === 'pages'}
      <div class="space-bar">
        <div class="space-pages-bar">
          <button
            class="space-pages-trigger"
            type="button"
            aria-haspopup="dialog"
            onclick={() => (pageListOpen = true)}
          >
            <FileText class="icon-sm" aria-hidden="true" />
            <span class="space-pages-word">Pages</span>
            <span class="space-pages-count">{spaceState.pages.length}</span>
          </button>
          <span class="space-pages-current">{spaceState.current?.title ?? 'No page open'}</span>
        </div>
        <div class="space-toolbar" role="toolbar" aria-label="Page actions">
          <!-- The word on a phone costs the bar a line, so the
               new page button is a glyph there and the word on the desktop.
               The label keeps one accessible name at every width. -->
          <Button variant="primary" size="sm" label="New page" class="space-new-page" disabled={creatingPage} onclick={() => void createPage()}>
            <span class="space-new-page-word">New page</span>
            <Plus class="icon-sm space-new-page-icon" aria-hidden="true" />
          </Button>
          {#if spaceState.current}
            <button class="btn btn--secondary btn--sm" type="button" aria-expanded={paneOpen} bind:this={agentTrigger} onclick={(event) => togglePane(event.currentTarget)}>
              {paneOpen ? 'Hide agent' : 'Agent'}
            </button>
            <DropdownMenu.Root open={moreOpen} onOpenChange={(next: boolean) => (moreOpen = next)}>
              <DropdownMenu.Trigger class="btn btn--secondary btn--sm" type="button" aria-haspopup="menu" aria-label="More page actions"><span class="space-more-word">More</span><Ellipsis class="icon-sm space-more-icon" aria-hidden="true" /></DropdownMenu.Trigger>
              <DropdownMenu.Portal>
                <DropdownMenu.Content class="menu-content space-page-menu" sideOffset={4} align="start">
                  <DropdownMenu.Item class="menu-item" onclick={() => void createPage(spaceState.current?.id ?? null)}>New subpage</DropdownMenu.Item>
                  <DropdownMenu.Item class="menu-item" onclick={onRename}>Rename</DropdownMenu.Item>
                  <DropdownMenu.Item class="menu-item" onclick={() => (moveOpen = !moveOpen)}>Move</DropdownMenu.Item>
                  <DropdownMenu.Item class="menu-item" onclick={() => void openRevisions()}>Revisions</DropdownMenu.Item>
                  <DropdownMenu.Item class="menu-item" onclick={() => void openFilePicker()}>Insert file</DropdownMenu.Item>
                  <DropdownMenu.Item class="menu-item" onclick={() => void exportPage()}>Export</DropdownMenu.Item>
                  <DropdownMenu.Item class="menu-item" onclick={toggleReadAloud}>
                    {#if speechActive}
                      <Square class="icon-sm" aria-hidden="true" /> Stop reading
                    {:else}
                      <Volume2 class="icon-sm" aria-hidden="true" /> Read aloud
                    {/if}
                  </DropdownMenu.Item>
                  <DropdownMenu.Item class="menu-item space-page-menu-danger" onclick={() => void archiveCurrent()}>Archive</DropdownMenu.Item>
                </DropdownMenu.Content>
              </DropdownMenu.Portal>
            </DropdownMenu.Root>
            {#if conversationId}
              <!-- A phone has no room for the words, so the
                   page chat is a glyph there and the word on the desktop. -->
              <a class="btn btn--secondary btn--sm space-page-chat-link" aria-label="Open page chat" href={'#/chat/' + encodeURIComponent(conversationId)}><span class="space-chat-word">Open page chat</span><MessageSquare class="icon-sm space-chat-icon" aria-hidden="true" /></a>
            {/if}
          {/if}
          <!-- The archived toggle lives with the page list; the phone keeps it in
               the toolbar because the list column is not on the phone. -->
          <label class="space-archived-toggle space-archived-toggle--phone"><input type="checkbox" bind:checked={showArchived} onchange={() => { spaceState.showArchived = showArchived; void spaceState.loadPages(); }} /> Archived</label>
        </div>
      </div>
    {/if}
  </header>

  {#if view === 'files'}
    <LibraryPage {assetId} />
  {:else}
    {#if moveOpen && spaceState.current}
      <form class="space-move-form" onsubmit={event => { event.preventDefault(); void moveCurrent(); }}>
        <label for="space-move-target">Move to</label>
        <select id="space-move-target" bind:value={moveTarget}>
          <option value="">Top level</option>
          {#each spaceState.pages.filter(page => page.id !== spaceState.current?.id && !isDescendantTarget(page)) as page (page.id)}
            <option value={page.id}>{page.title}</option>
          {/each}
        </select>
        <Button variant="primary" size="sm" type="submit">Move page</Button>
      </form>
    {/if}

    {#if filePickerOpen}
      <section class="space-library-picker" aria-label="Insert from Library">
        <div class="space-picker-heading"><h2>Insert from Library</h2><Button variant="ghost" size="sm" onclick={() => (filePickerOpen = false)}>Close</Button></div>
        {#if libraryState.loading}<p role="status">Loading Library…</p>
        {:else if libraryState.assets.length}
          <ul>
            {#each libraryState.assets as asset (asset.id)}
              {@const url = pageAttachmentUrl(asset.attachment_id)}
              <li>
                {#if url && /^image\/(?:png|jpeg|gif|webp|avif)$/i.test(asset.media_type)}
                  <img src={url} alt={asset.name} loading="lazy" />
                {:else}<span class="space-asset-icon" aria-hidden="true">{asset.kind.toUpperCase()}</span>{/if}
                <span>{asset.name}</span>
                <Button variant="secondary" size="sm" disabled={!url} onclick={() => void insertFile(asset)}>Insert</Button>
              </li>
            {/each}
          </ul>
        {:else}<p>No files in Library. Add files in the Files view first.</p>{/if}
      </section>
    {/if}

    {#if spaceState.headNotice}<p class="space-head-notice" role="status">{spaceState.headNotice}</p>{/if}
    {#if actionError}<p class="space-action-message" role="status">{actionError}</p>{/if}
    {#if speechError}
      <p class="space-action-message" role="alert">{speechError}</p>
    {:else if speechLoading}
      <p class="space-action-message" role="status">Preparing read-aloud…</p>
    {:else if speechActive}
      <p class="space-action-message" role="status">Reading aloud…</p>
    {/if}
    {#if spaceState.error && !spaceState.conflict}<p class="space-action-message" role="alert">{spaceState.error}</p>{/if}

    <PageListDialog
      open={pageListOpen}
      roots={spaceState.tree}
      selectedId={spaceState.current?.id ?? null}
      showArchived={spaceState.showArchived}
      onClose={() => (pageListOpen = false)}
      onSelect={id => void selectPage(id, 'sheet')}
      onRestore={id => void spaceState.restore(id)}
    />

    <div class="space-content" class:space-content--pane={paneOpen} class:space-content--list={!spaceState.current}>
      <!-- On a phone the page list is the page. With no page open the
           space used to be an empty editor canvas that asked the owner to
           find the new button, so the list stands there instead. -->
      {#if !spaceState.current}
        <section class="space-inline-pages" aria-label="Pages">
          <div class="space-inline-pages-head">
            <h2>Pages</h2>
            <span>{spaceState.pages.length}</span>
            <Button variant="primary" size="sm" onclick={() => void createPage()}>New page</Button>
            <label class="space-archived-toggle">
              <input type="checkbox" bind:checked={showArchived} onchange={() => { spaceState.showArchived = showArchived; void spaceState.loadPages(); }} /> Archived
            </label>
          </div>
          <PageTree
            roots={spaceState.tree}
            selectedId={null}
            showArchived={spaceState.showArchived}
            onSelect={id => void selectPage(id)}
            onRestore={id => void spaceState.restore(id)}
          />
        </section>
      {/if}
      <aside class="space-tree-panel" aria-label="Pages">
        <div class="space-panel-heading">
          <h2>Pages</h2><span>{spaceState.pages.length}</span>
          <label class="space-archived-toggle"><input type="checkbox" bind:checked={showArchived} onchange={() => { spaceState.showArchived = showArchived; void spaceState.loadPages(); }} /> Archived</label>
        </div>
        <PageTree
          roots={spaceState.tree}
          selectedId={spaceState.current?.id ?? null}
          showArchived={spaceState.showArchived}
          onSelect={id => void selectPage(id)}
          onRestore={id => void spaceState.restore(id)}
        />
      </aside>
      <PageEditor
        page={spaceState.current}
        title={spaceState.draftTitle}
        body={spaceState.draftBody}
        saving={spaceState.saving}
        dirty={spaceState.dirty}
        disabled={creatingPage}
        error={spaceState.error}
        conflict={spaceState.conflict}
        pendingProposalCount={spaceState.proposals.filter(proposal => proposal.page_id === spaceState.current?.id && proposal.status === 'pending').length}
        appliedProposalRevision={spaceState.appliedProposalRevision}
        libraryAssets={libraryState.assets}
        pageTree={spaceState.tree}
        notice={spaceState.checklistNotice}
        onTitleChange={value => (spaceState.draftTitle = value)}
        onBodyChange={value => (spaceState.draftBody = value)}
        onSave={() => void spaceState.save()}
        onReload={() => void reloadAppliedProposal()}
        onCopyDraft={() => void copyDraft()}
        onChatAboutPrompt={chatAboutPrompt}
        onCreateAssetReference={createAssetReference}
        onToggleChecklist={toggleChecklist}
        onAskForChange={askForChange}
        detailsOpen={detailsOpen}
        onToggleDetails={() => (detailsOpen = !detailsOpen)}
      />
      {#if paneOpen && spaceState.current}
        <PageAgentPane
          pageId={spaceState.current.id}
          instruction={paneInstruction}
          onInstructionHandled={() => (paneInstruction = '')}
          onClose={closePane}
        />
      {/if}
    </div>

    {#if detailsOpen && spaceState.current}
      <aside class="space-details" aria-label="Page details">
        <header class="space-details-head">
          <h2>Page details</h2>
          <Button variant="secondary" size="sm" onclick={() => (detailsOpen = false)}>Close</Button>
        </header>
        <PageDetails
          page={spaceState.current}
          revisions={spaceState.revisions}
          chats={spaceState.pageChats}
          libraryAssets={libraryState.assets}
          loadingRevisions={spaceState.loadingRevisions}
          loadingChats={spaceState.loadingPageChats}
          chatsError={spaceState.pageChatsError}
          creatingChat={creatingPageChat}
          onLoadRevisions={() => void spaceState.loadRevisions()}
          onLoadChats={() => void spaceState.loadPageChats()}
          onCreateChat={() => void askAboutPage()}
          onOpenChat={openPageChat}
          onRestoreRevision={revision => void restoreRevision(revision)}
          onRemoveAsset={id => void spaceState.removeAsset(id)}
        />
        <div class="page-living-grid">
          <PageRefreshControls page={spaceState.current} autoApplyBusy={spaceState.autoApplyBusy} onAutoApply={enabled => spaceState.setAutoApply(enabled)} />
          <PageSources
            pageId={spaceState.current.id}
            sources={spaceState.sources}
            loading={spaceState.loadingSources}
            adding={spaceState.addingSource}
            error={spaceState.sourcesError}
            onAdd={(input, context) => spaceState.addPageSource(input, context)}
            onRemove={source => spaceState.removePageSource(source)}
          />
          <PageProposalInbox
            page={spaceState.current}
            proposals={spaceState.proposals}
            baseRevisions={spaceState.proposalBaseRevisions}
            loading={spaceState.loadingProposals}
            applyingId={spaceState.applyingProposalId}
            rejectingId={spaceState.rejectingProposalId}
            error={spaceState.proposalsError}
            onReload={() => void spaceState.loadPageProposals()}
            onApply={proposalId => spaceState.applyPageProposal(proposalId)}
            onReject={proposalId => spaceState.rejectPageProposal(proposalId)}
          />
        </div>
      </aside>
    {/if}
  {/if}
</section>

<style>
  .space-page { display: flex; flex: 1; flex-direction: column; gap: .6rem; min-width: 0; min-height: 0; overflow-y: auto; overflow-x: hidden; padding: .85rem; }
  /* The heading, the views and the bar share one header. On
     the desktop the bar's own box is nothing, so the page actions take the
     row under the heading the way they always did. */
  .space-page-header { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: .5rem 1rem; }
  .space-page-heading { flex: 1 1 auto; min-width: 0; }
  .space-bar { display: contents; }
  .space-page-header h1 { margin: 0; font-size: var(--fs-2xl); }
  .space-refresh-summary { margin: .15rem 0 0; color: var(--text-muted, #888); font-size: var(--fs-md); }
  /* The page details are a drawer that stays closed until the
     owner opens it, so the document is the page. */
  .space-details { position: fixed; top: 0; right: 0; bottom: 0; z-index: 50; width: min(25rem, 94vw); overflow: auto; padding: .9rem; background: var(--surface, #fff); border-left: 1px solid var(--border, rgba(127,127,127,.22)); box-shadow: -10px 0 30px rgba(0,0,0,.16); }
  .space-details-head { display: flex; align-items: center; justify-content: space-between; gap: .5rem; margin-bottom: .7rem; }
  .space-details-head h2 { margin: 0; font-size: var(--fs-base); }
  .space-details :global(h2) { font-size: var(--fs-base); }
  .page-living-grid { display: grid; gap: .8rem; margin-top: 1rem; padding-top: .9rem; border-top: 1px solid var(--border, rgba(127,127,127,.22)); }
  .space-eyebrow { margin: 0 0 .1rem; color: var(--text-muted, #888); font-size: var(--fs-md); }
  .space-view-switch { display: inline-flex; padding: .2rem; gap: .15rem; border: 1px solid var(--border, rgba(127,127,127,.24)); border-radius: .6rem; }
  .space-view-switch button { border: 0; border-radius: .4rem; padding: .3rem .65rem; color: inherit; background: transparent; font-size: var(--fs-base); cursor: pointer; }
  .space-view-switch button[aria-selected="true"] { background: var(--surface-hover, rgba(127,127,127,.15)); font-weight: 650; }
  .space-toolbar { display: flex; align-items: center; gap: .35rem; flex-wrap: wrap; flex: 0 0 100%; }
  :global(.space-new-page-icon) { display: none; }
  :global(.space-more-icon) { display: none; }
  :global(.space-chat-icon) { display: none; }
  .space-archived-toggle { display: inline-flex; align-items: center; gap: .3rem; margin-left: auto; color: var(--text-muted, #888); font-size: var(--fs-md); }
  .space-move-form, .space-library-picker { display: flex; align-items: center; gap: .6rem; padding: .65rem; border: 1px solid var(--border, rgba(127,127,127,.24)); border-radius: .55rem; }
  .space-move-form select { min-width: 10rem; max-width: 24rem; padding: .4rem; color: inherit; background: var(--surface, transparent); }
  .space-library-picker { display: block; max-height: 18rem; overflow: auto; }
  .space-picker-heading { display: flex; justify-content: space-between; align-items: center; }
  .space-picker-heading h2 { margin: 0; font-size: var(--fs-lg); }
  .space-library-picker ul { display: grid; gap: .35rem; margin: .6rem 0 0; padding: 0; list-style: none; }
  .space-library-picker li { display: flex; align-items: center; gap: .6rem; min-width: 0; }
  .space-library-picker li > span:not(.space-asset-icon) { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .space-library-picker img { width: 2.25rem; height: 2.25rem; object-fit: cover; border-radius: .35rem; }
  .space-action-message { margin: 0; padding: .35rem .6rem; color: var(--danger, #b33); font-size: var(--fs-base); }
  /* The page is the surface. The frame that used to box the list
     and the document is gone, so the document sits on the page itself. */
  .space-content { display: grid; grid-template-columns: minmax(13rem, 15rem) minmax(0, 1fr); min-height: 30rem; height: calc(100dvh - 12rem); overflow: hidden; }
  .space-tree-panel { min-width: 0; min-height: 0; overflow: hidden; padding: .35rem .6rem .55rem 0; }
  .space-panel-heading { display: flex; align-items: center; gap: .4rem; padding: 0 .25rem .4rem; }
  .space-panel-heading h2 { margin: 0; font-size: var(--fs-base); }
  .space-panel-heading span { color: var(--text-muted, #888); font-size: var(--fs-md); }
  .space-asset-icon { display: grid; place-items: center; flex: 0 0 2.25rem; width: 2.25rem; height: 2.25rem; border-radius: .35rem; color: var(--text-muted, #888); background: var(--surface-hover, rgba(127,127,127,.12)); font-size: var(--fs-md); }
  @media (max-width: 1000px) { .space-content { grid-template-columns: minmax(10rem, 12rem) minmax(0, 1fr); } }
  .space-pages-bar { display: none; align-items: center; gap: .5rem; }
  .space-pages-trigger { display: inline-flex; align-items: center; gap: .4rem; min-height: 44px; padding: 0 .7rem; border: 1px solid var(--border, rgba(127,127,127,.24)); border-radius: .5rem; background: var(--surface, transparent); color: inherit; font: inherit; font-size: var(--fs-base); cursor: pointer; }
  .space-pages-trigger:focus-visible { outline: 2px solid var(--accent, #6c9fff); outline-offset: 1px; }
  .space-pages-count { padding: .05rem .4rem; border-radius: 999px; background: var(--surface-hover, rgba(127,127,127,.15)); font-size: var(--fs-md); }
  .space-pages-current { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text-muted, #888); font-size: var(--fs-base); }
  .space-head-notice { margin: 0; padding: .35rem .6rem; color: var(--text, inherit); background: color-mix(in srgb, var(--accent) 10%, transparent); border: 1px solid var(--border, rgba(127,127,127,.22)); border-radius: .5rem; font-size: var(--fs-base); }
  /* The pane is a fourth column beside the page. Below 1200px the
     details column steps aside, and below 1000px the pane shares the row with
     the editor. On a phone it is a full-height sheet over the page. */
  .space-content--pane { grid-template-columns: minmax(12rem, 15rem) minmax(0, 1fr) minmax(12rem, 16rem) minmax(17rem, 21rem); }
  @media (max-width: 1200px) { .space-content--pane { grid-template-columns: minmax(12rem, 15rem) minmax(0, 1fr) minmax(16rem, 20rem); } }
  @media (max-width: 1000px) { .space-content--pane { grid-template-columns: minmax(10rem, 12rem) minmax(0, 1fr); } .space-content--pane > :global(.page-agent-pane) { grid-column: 1 / -1; } }
  @media (max-width: 640px) { .space-content--pane > :global(.page-agent-pane) { position: fixed; inset: 0; z-index: 60; border-left: 0; background: var(--surface, #fff); } }
  @media (max-width: 640px) {
    /* The phone shows the page, not the workspace. The eyebrow
       and the refresh summary belong to the workspace, and the open page
       has its title in the document, so they step aside on a phone. */
    .space-eyebrow, .space-refresh-summary, .space-pages-current { display: none; }
    .space-page { gap: .4rem; padding: .5rem; }
    /* One row of chrome. The Space heading steps aside for the
       page, and the views, the page list and the page actions share the
       bar, so the document starts where the chrome does. */
    .space-page-header { flex-wrap: nowrap; gap: .3rem; }
    .space-page-heading { display: none; }
    .space-view-switch { flex: 0 0 auto; padding: .15rem; gap: .1rem; }
    .space-view-switch { padding: .1rem; }
    .space-view-switch button { padding: .25rem .26rem; font-size: var(--fs-md); }
    .space-bar { display: flex; flex: 1 1 auto; align-items: center; gap: .08rem; min-width: 0; }
    .space-pages-bar { display: flex; flex: 0 0 auto; gap: .2rem; }
    .space-pages-trigger { min-height: 34px; padding: 0 .22rem; gap: .2rem; font-size: var(--fs-md); }
    .space-pages-count { padding: .05rem .14rem; font-size: var(--fs-md); }
    /* The views switch already names Pages; on a phone the list control
       keeps the glyph and the count, and the word stays for its name. */
    .space-pages-word { position: absolute; width: 1px; height: 1px; padding: 0; margin: -1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; border: 0; }
    .space-toolbar { flex: 0 0 auto; gap: .08rem; }
    :global(.space-new-page) { width: 32px; min-width: 32px; padding: 0; }
    :global(.space-new-page-word) { display: none; }
    :global(.space-new-page-icon) { display: block; }
    :global(.space-more-word) { display: none; }
    :global(.space-more-icon) { display: block; }
    :global(.space-chat-word) { display: none; }
    :global(.space-chat-icon) { display: block; }
    .space-content { grid-template-columns: minmax(0, 1fr); grid-template-rows: minmax(0, 1fr); height: calc(100dvh - 9rem); min-height: 24rem; } .space-tree-panel { display: none; } .space-toolbar :global(.btn) { padding-inline: .3rem; } .space-archived-toggle { margin-left: 0; gap: .18rem; font-size: var(--fs-md); } .space-move-form { align-items: flex-start; flex-direction: column; } }

  /* On a phone the page list is the page. With no page open the
     editor's empty canvas is replaced by the list, and the toolbar and the
     page control step aside: every action in the toolbar but the new-page
     one needs a page to act on. */
  .space-inline-pages { display: none; min-height: 0; padding: .7rem; overflow: hidden; }
  .space-inline-pages-head { display: flex; align-items: center; gap: .5rem; padding: .1rem .25rem .6rem; }
  .space-inline-pages-head h2 { margin: 0; font-size: var(--fs-lg); }
  .space-inline-pages-head > span { color: var(--text-muted, #888); font-size: var(--fs-md); }
  .space-inline-pages-head :global(.btn) { margin-left: auto; }
  @media (max-width: 640px) {
    .space-inline-pages { display: flex; flex-direction: column; }
    .space-page.no-page-open .space-toolbar { display: none; }
    .space-page.no-page-open .space-pages-bar { display: none; }
    .space-page.no-page-open .space-bar { display: none; }
    .space-page.no-page-open :global(.space-editor) { display: none; }
    /* The toolbar and the Pages control give back 112 pixels while no
       page is open, so the list takes the height they freed. The content
       fills the page instead of keeping the fixed height it had when both
       were on the phone, and the with-a-page state keeps its own. */
    .space-page.no-page-open .space-content { height: auto; flex: 1; }
    /* The phone's list is the primary target, so its rows meet the house
       44-pixel target the desktop column does not have to meet. */
    .space-inline-pages :global(.space-tree-item) { min-height: 44px; }
  }
  /* With no page open the editor and the details column have nothing to
     show, so the page list takes the whole row instead of leaving two empty
     columns beside it. */
  .space-content--list { grid-template-columns: minmax(0, 1fr); }
  .space-content--list > :global(.space-editor) { display: none; }
  .space-archived-toggle--phone { display: none; }
  @media (max-width: 640px) { .space-archived-toggle--phone { display: inline-flex; } }
  :global(.space-page-menu) { min-width: 11rem; }
  :global(.space-page-menu-danger) { color: var(--danger, #b33); }
</style>
