<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { ChevronDown, ChevronRight } from '@lucide/svelte';
  import { renderMarkdown } from '../../markdown';
  import { pageTaskItemText } from '../../page-task-items';
  import type { LibraryAsset } from '../../api';
  import type { PageDetail } from '../../space-api';
  import type { PageTreeNode } from '../../space-state.svelte';
  import { deleteSection, duplicateSection, moveSection, sectionAnchor, splitPageSections, type PageSection } from '../../page-sections';
  import Button from '../ui/Button.svelte';
  import PageSectionMenu from './PageSectionMenu.svelte';
  import PageBody from './PageBody.svelte';
  import PageInsertMenu from './PageInsertMenu.svelte';
  import {
    insertBlockOverSelection,
    insertReplacingSelection,
    isBlockInsertItem,
    type PageAssetReference,
    type PageInsertChoice
  } from './page-insert-content';

  let {
    page,
    title,
    body,
    saving,
    dirty,
    error,
    conflict,
    pendingProposalCount = 0,
    appliedProposalRevision = null,
    notice = '',
    disabled = false,
    libraryAssets = [],
    pageTree = [],
    agentWriting = false,
    onTitleChange,
    onBodyChange,
    onSave,
    onReload,
    onCopyDraft,
    onChatAboutPrompt,
    onCreateAssetReference,
    onToggleChecklist,
    onAskForChange
  }: {
    page: PageDetail | null;
    title: string;
    body: string;
    saving: boolean;
    dirty: boolean;
    error: string;
    conflict: { currentRevision: number; currentBodySha256: string; sourceRunId?: string | null } | null;
    pendingProposalCount?: number;
    appliedProposalRevision?: number | null;
    /** A short confirmation of the last checklist change. */
    notice?: string;
    disabled?: boolean;
    onTitleChange: (value: string) => void;
    onBodyChange: (value: string) => void;
    onSave: () => void;
    onReload: () => void;
    onCopyDraft: () => void;
    /** The Library assets the insert menu offers. */
    libraryAssets?: LibraryAsset[];
    /** The page tree the link-to-page picker offers. */
    pageTree?: PageTreeNode[];
    /** An agent is writing the page, so an open chart fence is still being generated. */
    agentWriting?: boolean;
    /** A prompt card in the preview was activated. */
    onChatAboutPrompt?: (promptText: string) => void;
    /** Create the page_assets reference for an inserted image; false refuses the insert. */
    onCreateAssetReference?: (reference: PageAssetReference) => boolean | Promise<boolean>;
    /** Check or uncheck one checklist item of the saved page. */
    onToggleChecklist?: (line: number, checked: boolean, expectText: string) => boolean | Promise<boolean>;
    /** Space M007: ask the agent for a change to one section. */
    onAskForChange?: (heading: string, trigger?: HTMLElement | null) => void;
  } = $props();

  let editorTextarea = $state<HTMLTextAreaElement | null>(null);
  let previewPane = $state<HTMLElement | null>(null);
  let insertOpen = $state(false);
  let insertAnchor = $state<HTMLElement | null>(null);
  let insertSelection = $state<{ start: number; end: number } | undefined>(undefined);
  let foldedKeys = $state<string[]>([]);
  let foldPageId = '';
  let openMenuKey = $state<string | null>(null);
  let actionMessage = $state('');
  let anchorHighlightKey = $state<string | null>(null);
  let anchoredPageId = '';
  let anchorTimer: number | null = null;
  let dragState: { key: string; pointerId: number; targetKey: string | null; originalBody: string; moved: boolean } | null = null;
  let suppressNextHandleClick = false;

  /**
   * Space M007: the caret and the scroll of the editor, kept across a change
   * that did not come from the owner's own typing.
   *
   * The editor is a controlled textarea, so the browser moves the caret to the
   * end of the text whenever the draft changes underneath the owner. A merged
   * agent write puts text into the draft under the owner's cursor, and the
   * owner would lose their place.
   */
  let pendingCaret: number | null = null;
  let pendingScroll = 0;
  /** The body the owner typed, so their own typing is not treated as a change. */
  let typedValue: string | null = null;
  /** The body the editor last showed, so a change can be recognised. */
  let lastBody = '';

  /**
   * The place the owner left in the editor: the caret and the scroll.
   *
   * The editor is a controlled textarea, so the browser moves the caret to the
   * end of the text whenever the draft changes underneath the owner. A merged
   * agent write puts text into the draft under the owner's cursor, and the
   * owner would lose their place. The place is remembered as the owner works
   * and put back after a change that did not come from their typing.
   */
  function rememberEditorPlace(): void {
    const element = editorTextarea;
    if (!element) return;
    pendingCaret = element.selectionStart;
    pendingScroll = element.scrollTop;
  }

  // The effect runs after the new body reached the textarea, so it puts the
  // caret and the scroll back where the owner left them.
  $effect(() => {
    const next = body;
    const typed = typedValue;
    typedValue = null;
    if (next === lastBody) return;
    lastBody = next;
    // The owner's own typing keeps the caret the browser gave it.
    if (typed !== null && typed === next) return;
    const position = Math.min(pendingCaret ?? 0, next.length);
    const scroll = pendingScroll;
    void tick().then(() => {
      const element = editorTextarea;
      if (!element) return;
      element.setSelectionRange(position, position);
      element.scrollTop = scroll;
    });
  });

  const sections = $derived(splitPageSections(body));

  /** Lines before a character offset, so a checklist checkbox addresses its line in the whole body. */
  function lineOffsetAt(offset: number): number {
    let count = 0;
    const limit = Math.min(offset, body.length);
    for (let index = 0; index < limit; index += 1) {
      if (body.charCodeAt(index) === 10) count += 1;
    }
    return count;
  }

  function openInsertMenu(event?: Event): void {
    const target = event?.currentTarget;
    if (target instanceof HTMLElement) insertAnchor = target;
    insertSelection = undefined;
    insertOpen = true;
  }

  function closeInsertMenu(): void {
    insertOpen = false;
    insertSelection = undefined;
  }

  /** The slash stays in the draft until an item is chosen; the menu replaces it. */
  function handleEditorInput(event: Event): void {
    const target = event.currentTarget as HTMLTextAreaElement;
    rememberEditorPlace();
    typedValue = target.value;
    onBodyChange(target.value);
    const caret = target.selectionStart;
    const before = target.value.slice(0, caret);
    const lineStart = before.lastIndexOf('\n') + 1;
    if (before.slice(lineStart) !== '/') return;
    insertSelection = { start: caret - 1, end: caret };
    insertOpen = true;
  }

  function applyInsertChoice(choice: PageInsertChoice): number {
    const edit = isBlockInsertItem(choice.id)
      ? insertBlockOverSelection(body, choice.markdown, choice.selection.start, choice.selection.end)
      : insertReplacingSelection(body, choice.markdown, choice.selection.start, choice.selection.end);
    onBodyChange(edit.value);
    return edit.caret;
  }

  function handleChecklistClick(event: MouseEvent): void {
    void toggleChecklistItem(event);
  }

  async function toggleChecklistItem(event: MouseEvent): Promise<void> {
    const target = event.target;
    if (!(target instanceof HTMLInputElement)) return;
    if (!target.matches('input.page-task-item')) return;
    if (!previewPane?.contains(target)) return;
    const line = Number(target.dataset.taskLine);
    if (!Number.isInteger(line) || line < 0) return;
    const expectText = pageTaskItemText(body, line);
    if (expectText === null) return;
    const checked = target.checked;
    const previous = !checked;
    if (!onToggleChecklist) {
      target.checked = previous;
      return;
    }
    const applied = await onToggleChecklist(line, checked, expectText);
    if (!applied) target.checked = previous;
  }

  /**
   * Insert text at the caret of the editor.
   *
   * The Space page surface uses this to place a picked image or a page link
   * exactly where the owner was typing. It edits the draft and never saves.
   */
  export function insertAtCaret(text: string): number {
    const target = editorTextarea;
    const start = target?.selectionStart ?? body.length;
    const end = target?.selectionEnd ?? start;
    const edit = insertReplacingSelection(body, text, start, end);
    onBodyChange(edit.value);
    void tick().then(() => {
      target?.focus();
      target?.setSelectionRange(edit.caret, edit.caret);
    });
    return edit.caret;
  }

  function handleEditorKeydown(event: KeyboardEvent) {
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 's') {
      event.preventDefault();
      event.stopPropagation();
      onSave();
    }
  }

  function sectionForKey(source: string, key: string): PageSection | undefined {
    return splitPageSections(source).find(section => section.headingKey === key);
  }

  function sectionTitle(section: PageSection): string {
    return section.headingText ?? 'Untitled section';
  }

  function childSections(key: string): PageSection[] {
    return sections.filter(section => section.parentHeadingKey === key && section.headingKey !== null);
  }

  function siblingSections(source: string, section: PageSection): PageSection[] {
    return splitPageSections(source).filter(candidate =>
      candidate.headingKey !== null && candidate.parentHeadingKey === section.parentHeadingKey
    );
  }

  function canMove(key: string, delta: number): boolean {
    const current = sectionForKey(body, key);
    if (!current) return false;
    const siblings = siblingSections(body, current);
    const index = siblings.findIndex(section => section.headingKey === key);
    return index + delta >= 0 && index + delta < siblings.length;
  }

  function foldStorageKey(id: string): string {
    return 'eggui.pageFolds.' + id;
  }

  function readFoldedKeys(id: string): string[] {
    try {
      const value: unknown = JSON.parse(window.localStorage.getItem(foldStorageKey(id)) ?? '[]');
      return Array.isArray(value) ? value.filter((entry): entry is string => typeof entry === 'string') : [];
    } catch {
      return [];
    }
  }

  $effect(() => {
    const id = page?.id;
    const known = new Set(sections.flatMap(section => section.headingKey ? [section.headingKey] : []));
    if (!id) {
      foldPageId = '';
      foldedKeys = [];
      return;
    }
    if (foldPageId !== id) {
      foldPageId = id;
      foldedKeys = readFoldedKeys(id);
    }
    const pruned = Array.from(new Set(foldedKeys.filter(key => known.has(key))));
    if (pruned.length !== foldedKeys.length || pruned.some((key, index) => key !== foldedKeys[index])) foldedKeys = pruned;
    try {
      window.localStorage.setItem(foldStorageKey(id), JSON.stringify(pruned));
    } catch {
      // Folding is a local view preference; the editor remains usable if storage is unavailable.
    }
  });

  $effect(() => {
    const active = openMenuKey;
    if (active && !sections.some(section => section.headingKey === active)) openMenuKey = null;
  });

  function toggleFold(key: string) {
    const previewScroll = previewPane?.scrollTop ?? 0;
    const sourceScroll = editorTextarea?.scrollTop ?? 0;
    foldedKeys = foldedKeys.includes(key) ? foldedKeys.filter(value => value !== key) : [...foldedKeys, key];
    void tick().then(() => {
      if (previewPane) previewPane.scrollTop = previewScroll;
      if (editorTextarea) editorTextarea.scrollTop = sourceScroll;
    });
  }

  function missingSection(): void {
    actionMessage = 'That section is no longer in the draft.';
  }


  function focusHandle(key: string): void {
    void tick().then(() => requestAnimationFrame(() => {
      const handle = Array.from(document.querySelectorAll<HTMLButtonElement>('[data-section-handle]'))
        .find(candidate => candidate.dataset.sectionHandle === key);
      handle?.focus();
    }));
  }

  function positionMessage(titleText: string, position: number, total: number): string {
    return 'Moved “' + titleText + '” to position ' + position + ' of ' + total + '.';
  }

  function moveOne(key: string, delta: number): void {
    if (disabled) return;
    const current = sectionForKey(body, key);
    if (!current?.headingKey) {
      missingSection();
      return;
    }
    const siblings = siblingSections(body, current);
    const index = siblings.findIndex(section => section.headingKey === key);
    const destination = siblings[index + delta];
    if (!destination) {
      actionMessage = 'No sibling section in that direction.';
      return;
    }
    const nextBody = moveSection(body, key, delta);
    if (nextBody === body) return;
    const focusSection = splitPageSections(nextBody).find(section => section.startOffset === destination.startOffset);
    onBodyChange(nextBody);
    actionMessage = positionMessage(sectionTitle(current), index + delta + 1, siblings.length);
    if (focusSection?.headingKey) focusHandle(focusSection.headingKey);
  }

  function handleMove(key: string, delta: number): void {
    moveOne(key, delta);
  }

  function handleDuplicate(key: string): void {
    if (disabled) return;
    const current = sectionForKey(body, key);
    if (!current?.headingKey) {
      missingSection();
      return;
    }
    const nextBody = duplicateSection(body, key);
    if (nextBody !== body) {
      onBodyChange(nextBody);
      actionMessage = 'Duplicated “' + sectionTitle(current) + '”.';
    }
  }

  function handleDelete(key: string): void {
    if (disabled) return;
    const current = sectionForKey(body, key);
    if (!current?.headingKey) {
      missingSection();
      return;
    }
    const titleText = sectionTitle(current);
    if (!window.confirm('Delete the “' + titleText + '” section?')) return;
    const nextBody = deleteSection(body, key);
    if (nextBody !== body) {
      onBodyChange(nextBody);
      actionMessage = 'Deleted “' + titleText + '”.';
    }
  }

  function handleInsert(key: string, heading: string): void {
    if (disabled) return;
    const current = sectionForKey(body, key);
    if (!current?.headingKey || current.level === null) {
      missingSection();
      return;
    }
    const titleText = heading.trim();
    if (!titleText) return;
    const newline = body.includes('\r\n') ? '\r\n' : '\n';
    const prefix = current.endOffset > 0 && body[current.endOffset - 1] !== '\n' ? newline : '';
    const headingPrefix = '#'.repeat(current.level) + ' ';
    const insertion = prefix + headingPrefix + titleText + newline;
    const insertionAt = current.endOffset;
    onBodyChange(body.slice(0, insertionAt) + insertion + body.slice(insertionAt));
    actionMessage = 'Inserted “' + titleText + '”.';
    const caret = insertionAt + prefix.length + headingPrefix.length + titleText.length;
    void tick().then(() => requestAnimationFrame(() => {
      editorTextarea?.focus();
      editorTextarea?.setSelectionRange(caret, caret);
    }));
  }

  async function handleCopyLink(key: string): Promise<void> {
    const current = sectionForKey(body, key);
    if (!current?.headingKey || !page) {
      missingSection();
      return;
    }
    const url = window.location.origin + window.location.pathname + '#/space/pages/' +
      encodeURIComponent(page.id) + '#' + sectionAnchor(key);
    try {
      if (!navigator.clipboard?.writeText) throw new Error('Clipboard is unavailable');
      await navigator.clipboard.writeText(url);
      actionMessage = 'Copied link to “' + sectionTitle(current) + '”.';
    } catch {
      actionMessage = 'Could not copy the section link.';
    }
  }

  function handleHandleClick(): boolean {
    if (!suppressNextHandleClick) return true;
    suppressNextHandleClick = false;
    return false;
  }

  function handleHandleKeydown(key: string, event: KeyboardEvent): void {
    if (disabled || !event.altKey || (event.key !== 'ArrowUp' && event.key !== 'ArrowDown')) return;
    event.preventDefault();
    event.stopPropagation();
    moveOne(key, event.key === 'ArrowUp' ? -1 : 1);
  }

  function handlePointerDown(key: string, event: PointerEvent): void {
    if (disabled || event.button !== 0) return;
    dragState = { key, pointerId: event.pointerId ?? 0, targetKey: null, originalBody: body, moved: false };
  }

  function sectionKeyAt(event: PointerEvent): string | null {
    const eventTarget = event.target instanceof Element ? event.target.closest<HTMLElement>('[data-section-key]') : null;
    const pointTarget = document.elementFromPoint?.(event.clientX, event.clientY);
    const pointSection = pointTarget instanceof Element ? pointTarget.closest<HTMLElement>('[data-section-key]') : null;
    return pointSection?.dataset.sectionKey ?? eventTarget?.dataset.sectionKey ?? null;
  }

  function handlePointerMove(event: PointerEvent): void {
    if (!dragState || dragState.pointerId !== (event.pointerId ?? 0)) return;
    const targetKey = sectionKeyAt(event);
    const source = sectionForKey(body, dragState.key);
    const target = targetKey ? sectionForKey(body, targetKey) : undefined;
    if (!source || !target || target.parentHeadingKey !== source.parentHeadingKey || targetKey === dragState.key) return;
    dragState = { ...dragState, targetKey, moved: true };
  }

  function moveToDropTarget(key: string, targetKey: string): void {
    let draft = body;
    let current = sectionForKey(draft, key);
    const target = sectionForKey(draft, targetKey);
    if (!current?.headingKey || !target?.headingKey) {
      missingSection();
      return;
    }
    if (current.parentHeadingKey !== target.parentHeadingKey) return;
    const siblings = siblingSections(draft, current);
    const targetIndex = siblings.findIndex(section => section.headingKey === targetKey);
    let currentIndex = siblings.findIndex(section => section.headingKey === current?.headingKey);
    if (currentIndex === targetIndex) return;
    const direction = currentIndex < targetIndex ? 1 : -1;
    const steps = Math.abs(targetIndex - currentIndex);
    const titleText = sectionTitle(current);
    let movingKey = current.headingKey;
    for (let step = 0; step < steps; step += 1) {
      const liveSection = sectionForKey(draft, movingKey);
      if (!liveSection?.headingKey) {
        missingSection();
        return;
      }
      const liveSiblings = siblingSections(draft, liveSection);
      const liveIndex = liveSiblings.findIndex(section => section.headingKey === liveSection.headingKey);
      const destination = liveSiblings[liveIndex + direction];
      if (!destination) break;
      const destinationOffset = destination.startOffset;
      draft = moveSection(draft, liveSection.headingKey, direction);
      const movedSection = splitPageSections(draft).find(section => section.startOffset === destinationOffset);
      if (!movedSection?.headingKey) break;
      movingKey = movedSection.headingKey;
      currentIndex = liveIndex + direction;
    }
    if (draft === body) return;
    onBodyChange(draft);
    actionMessage = positionMessage(titleText, currentIndex + 1, siblings.length);
    focusHandle(movingKey);
  }

  function handlePointerUp(event: PointerEvent): void {
    if (!dragState || dragState.pointerId !== (event.pointerId ?? 0)) return;
    const started = dragState;
    const targetKey = sectionKeyAt(event) ?? started.targetKey;
    dragState = null;
    if (started.moved && targetKey && targetKey !== started.key) {
      suppressNextHandleClick = true;
      moveToDropTarget(started.key, targetKey);
    }
  }

  function handlePointerCancel(event: PointerEvent): void {
    if (!dragState || dragState.pointerId !== (event.pointerId ?? 0)) return;
    const key = dragState.key;
    dragState = null;
    suppressNextHandleClick = true;
    focusHandle(key);
  }

  function handleWindowKeydown(event: KeyboardEvent): void {
    if (event.key !== 'Escape' || !dragState) return;
    event.preventDefault();
    const key = dragState.key;
    // The drag is applied only on pointer release, so its original body is still intact.
    dragState = null;
    suppressNextHandleClick = true;
    focusHandle(key);
  }

  async function followSectionAnchor(): Promise<void> {
    const hash = window.location.hash;
    const lastHash = hash.lastIndexOf('#');
    if (lastHash < 0) return;
    const fragment = hash.slice(lastHash + 1);
    if (!fragment.startsWith('sec-')) return;
    const target = splitPageSections(body).find(section => section.headingKey && sectionAnchor(section.headingKey) === fragment);
    if (!target?.headingKey) {
      actionMessage = 'Section link not found. Showing the top of the page.';
      previewPane?.scrollTo?.({ top: 0, left: 0, behavior: 'auto' });
      return;
    }
    const ancestors: string[] = [];
    let parent = target.parentHeadingKey;
    while (parent) {
      ancestors.push(parent);
      parent = splitPageSections(body).find(section => section.headingKey === parent)?.parentHeadingKey ?? null;
    }
    if (ancestors.length) foldedKeys = foldedKeys.filter(key => !ancestors.includes(key));
    await tick();
    const element = document.getElementById(sectionAnchor(target.headingKey));
    if (!element) {
      actionMessage = 'Section link not found. Showing the top of the page.';
      previewPane?.scrollTo?.({ top: 0, left: 0, behavior: 'auto' });
      return;
    }
    element.scrollIntoView?.({ block: 'start' });
    anchorHighlightKey = target.headingKey;
    actionMessage = '';
    if (anchorTimer !== null) window.clearTimeout(anchorTimer);
    anchorTimer = window.setTimeout(() => {
      anchorHighlightKey = null;
      anchorTimer = null;
    }, 2400);
  }

  $effect(() => {
    const id = page?.id;
    if (!id || anchoredPageId === id) return;
    anchoredPageId = id;
    void tick().then(() => followSectionAnchor());
  });

  onMount(() => () => {
    if (anchorTimer !== null) window.clearTimeout(anchorTimer);
  });
</script>

<svelte:window
  onclick={handleChecklistClick}
  onkeydowncapture={handleWindowKeydown}
  onpointermove={handlePointerMove}
  onpointerup={handlePointerUp}
  onpointercancel={handlePointerCancel}
/>

<section class="space-editor" aria-label="Page editor">
  {#if page}
    <header class="space-editor-head">
      <label class="sr-only" for="space-page-title">Page title</label>
      <input
        id="space-page-title"
        class="space-editor-title"
        value={title}
        maxlength="160"
        aria-label="Page title"
        disabled={disabled}
        oninput={event => onTitleChange(event.currentTarget.value)}
      />
      <div class="space-editor-save">
        <button
          type="button"
          class="btn btn--secondary btn--sm"
          aria-haspopup="menu"
          aria-expanded={insertOpen}
          disabled={disabled}
          onclick={openInsertMenu}
        >Insert</button>
        <span class="space-save-status" role="status">{dirty ? 'Unsaved changes' : 'Saved'}</span>
        <Button variant="primary" size="sm" disabled={disabled || !dirty || saving} onclick={onSave}>{saving ? 'Saving…' : 'Save'}</Button>
      </div>
    </header>
    {#if pendingProposalCount > 0}
      <p class="space-proposal-notice" role="status">{pendingProposalCount} pending {pendingProposalCount === 1 ? 'proposal needs' : 'proposals need'} review. Your editor has not been reloaded.</p>
    {/if}
    {#if appliedProposalRevision !== null}
      <div class="space-applied-notice" role="status">
        <span>A proposal was applied as revision {appliedProposalRevision}. Your open editor and draft were not reloaded.</span>
        <Button variant="secondary" size="sm" onclick={onReload}>Reload current page</Button>
      </div>
    {/if}
    {#if conflict}
      <div class="space-conflict" role="alert">
        <div>
          <strong>Save conflict</strong>
          <p>This page is now revision {conflict.currentRevision}{#if conflict.sourceRunId}, moved by run <code>{conflict.sourceRunId}</code>{/if}. Your draft remains unchanged.</p>
        </div>
        <div class="space-conflict-actions">
          <Button variant="secondary" size="sm" onclick={onReload}>Reload current</Button>
          <Button variant="secondary" size="sm" onclick={onCopyDraft}>Copy my draft</Button>
        </div>
      </div>
    {/if}
    {#if error && !conflict}<p class="space-editor-error" role="alert">{error}</p>{/if}
    <div class="space-editor-panes">
      <label class="space-editor-source">
        <span>Markdown</span>
        <textarea
          bind:this={editorTextarea}
          aria-label="Markdown editor"
          spellcheck="false"
          value={body}
          disabled={disabled}
          oninput={handleEditorInput}
          onclick={rememberEditorPlace}
          onkeyup={rememberEditorPlace}
          onselect={rememberEditorPlace}
          onfocus={rememberEditorPlace}
          onscroll={rememberEditorPlace}
          onkeydown={handleEditorKeydown}
        ></textarea>
      </label>
      <section class="space-editor-preview" aria-label="Rendered preview">
        <h2>Preview</h2>
        <div class="space-preview markdown" bind:this={previewPane}>
          {#if sections.some(section => section.headingKey !== null)}
            {#if sections[0]?.headingKey === null}
              {@render renderBody(sections[0].startOffset, sections[0].endOffset, 'preamble')}
            {/if}
            {#each sections.filter(section => section.headingKey !== null && section.parentHeadingKey === null) as section (section.headingKey)}
              {@render renderSection(section)}
            {/each}
          {:else}
            {@render renderBody(0, body.length, 'page')}
          {/if}
        </div>
      </section>
    </div>
    {#if actionMessage}<p class="page-section-action-message" role="status" aria-live="polite">{actionMessage}</p>{/if}
    {#if notice}<p class="page-section-action-message page-checklist-notice" role="status" aria-live="polite">{notice}</p>{/if}
    <PageInsertMenu
      open={insertOpen}
      anchor={insertAnchor}
      assets={libraryAssets}
      pageTree={pageTree}
      textarea={editorTextarea}
      insertionSelection={insertSelection}
      onOpenChange={open => { insertOpen = open; if (!open) insertSelection = undefined; }}
      onChoose={applyInsertChoice}
      onCreateImageReference={reference => (onCreateAssetReference ? onCreateAssetReference(reference) : false)}
    />
  {:else}
    <div class="space-editor-empty">
      <h1>Pages</h1>
      <p>Select a page or create a new one.</p>
    </div>
  {/if}
</section>

{#snippet renderSection(section: PageSection)}
  {@const key = section.headingKey!}
  {@const children = childSections(key)}
  {@const firstChildOffset = children[0]?.startOffset ?? section.endOffset}
  {@const lastChildEnd = children[children.length - 1]?.endOffset ?? section.bodyStart}
  {@const folded = foldedKeys.includes(key)}
  <article
    class="page-section-preview"
    class:is-anchor-highlight={anchorHighlightKey === key}
    data-section-key={key}
    id={sectionAnchor(key)}
  >
    <header class="page-section-heading-row">
      <div class="page-section-heading-copy">
        {@html renderMarkdown(body.slice(section.startOffset, section.bodyStart))}
      </div>
      <button
        class="page-section-fold"
        type="button"
        aria-label={folded ? 'Unfold section ' + section.headingText : 'Fold section ' + section.headingText}
        aria-expanded={!folded}
        aria-controls={'page-section-body-' + sectionAnchor(key)}
        onclick={() => toggleFold(key)}
      >
        {#if folded}<ChevronRight size={16} aria-hidden="true" />{:else}<ChevronDown size={16} aria-hidden="true" />{/if}
      </button>
      <PageSectionMenu
        headingKey={key}
        headingText={section.headingText ?? 'Untitled section'}
        open={openMenuKey === key}
        disabled={disabled}
        canMoveUp={canMove(key, -1)}
        canMoveDown={canMove(key, 1)}
        onOpenChange={open => { openMenuKey = open ? key : openMenuKey === key ? null : openMenuKey; }}
        onInsert={handleInsert}
        onMove={handleMove}
        onDuplicate={handleDuplicate}
        onCopyLink={handleCopyLink}
        onDelete={handleDelete}
        onAskForChange={onAskForChange ? (key, heading, trigger) => onAskForChange?.(heading, trigger) : undefined}
        onHandleClick={handleHandleClick}
        onHandlePointerDown={event => handlePointerDown(key, event)}
        onHandleKeydown={event => handleHandleKeydown(key, event)}
      />
    </header>
    <div class="page-section-body" id={'page-section-body-' + sectionAnchor(key)} hidden={folded}>
      {#if children.length}
        {@render renderBody(section.bodyStart, firstChildOffset, key)}
        {#each children as child (child.headingKey)}
          {@render renderSection(child)}
        {/each}
        {@render renderBody(lastChildEnd, section.endOffset, key + '-tail')}
      {:else}
        {@render renderBody(section.bodyStart, section.endOffset, key)}
      {/if}
    </div>
  </article>
{/snippet}

{#snippet renderBody(from: number, to: number, key: string)}
  <PageBody
    body={body.slice(from, to)}
    pageId={page?.id ?? ''}
    sectionKey={key}
    {agentWriting}
    onChatAboutPrompt={prompt => onChatAboutPrompt?.(prompt)}
    lineOffset={lineOffsetAt(from)}
    readOnlyChecks={dirty}
  />
{/snippet}

<style>
  .space-editor { display: flex; flex-direction: column; min-width: 0; min-height: 0; height: 100%; }
  .space-editor-head { display: flex; align-items: center; gap: 1rem; padding: .65rem .9rem; border-bottom: 1px solid var(--border, rgba(127,127,127,.22)); }
  .space-editor-title { flex: 1; min-width: 0; border: 1px solid transparent; border-radius: .4rem; padding: .4rem .5rem; color: inherit; background: transparent; font: inherit; font-size: 1rem; font-weight: 650; }
  .space-editor-title:focus { border-color: var(--border, rgba(127,127,127,.4)); outline: none; }
  .space-editor-save { display: flex; align-items: center; gap: .6rem; }
  .space-save-status { color: var(--text-muted, #888); font-size: .78rem; white-space: nowrap; }
  .space-editor-panes { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); grid-template-rows: minmax(16rem, 1fr); gap: 1rem; flex: 1; min-height: 0; padding: .8rem; overflow: auto; }
  .space-editor-source, .space-editor-preview { display: flex; flex-direction: column; box-sizing: border-box; height: 100%; min-height: 16rem; min-width: 0; }
  .space-editor-source > span, .space-editor-preview h2 { flex: 0 0 auto; margin: 0 0 .5rem; color: var(--text-muted, #888); font-size: .78rem; font-weight: 600; }
  .space-editor-source textarea { flex: 1; min-height: 0; width: 100%; resize: vertical; box-sizing: border-box; border: 1px solid var(--border, rgba(127,127,127,.24)); border-radius: .5rem; padding: .75rem; color: inherit; background: var(--surface, transparent); font: .88rem/1.55 var(--font-mono, monospace); }
  .space-editor-preview { overflow: auto; }
  .space-preview { flex: 1; min-height: 0; overflow-wrap: anywhere; }
  .page-section-preview { min-width: 0; border-bottom: 1px solid var(--border, rgba(127,127,127,.16)); scroll-margin-top: .75rem; }
  .page-section-preview .page-section-preview { margin-left: .7rem; }
  .page-section-heading-row { display: flex; align-items: center; gap: .35rem; min-width: 0; }
  .page-section-heading-copy { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  .page-section-heading-copy :global(h1), .page-section-heading-copy :global(h2), .page-section-heading-copy :global(h3), .page-section-heading-copy :global(h4), .page-section-heading-copy :global(h5), .page-section-heading-copy :global(h6) { margin: .8rem 0 .35rem; }
  .page-section-fold { display: inline-flex; flex: 0 0 auto; align-items: center; justify-content: center; width: 28px; height: 28px; padding: 0; border: 1px solid transparent; border-radius: .35rem; background: transparent; color: var(--muted, #888); cursor: pointer; }
  .page-section-fold:hover { background: var(--surface-raised, rgba(127,127,127,.12)); color: inherit; }
  .page-section-fold:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .page-section-body[hidden] { display: none; }
  .page-section-action-message { flex: 0 0 auto; margin: 0; padding: .35rem .9rem; color: var(--text, inherit); border-top: 1px solid var(--border, rgba(127,127,127,.16)); font-size: .82rem; }
  .page-section-preview.is-anchor-highlight { border-radius: .35rem; background: color-mix(in srgb, var(--accent) 14%, transparent); box-shadow: 0 0 0 2px color-mix(in srgb, var(--accent) 55%, transparent); }
  .space-proposal-notice { margin: 0; padding: .45rem .9rem; color: var(--text, inherit); background: color-mix(in srgb, #d9872e 12%, transparent); border-bottom: 1px solid var(--border, rgba(127,127,127,.22)); font-size: .82rem; }
  .space-applied-notice { display: flex; justify-content: space-between; align-items: center; gap: .6rem; padding: .45rem .9rem; color: var(--text, inherit); background: color-mix(in srgb, #268b48 10%, transparent); border-bottom: 1px solid var(--border, rgba(127,127,127,.22)); font-size: .82rem; }
  .space-conflict { display: flex; justify-content: space-between; align-items: center; gap: 1rem; padding: .75rem 1rem; color: var(--text, inherit); background: color-mix(in srgb, #d9872e 13%, transparent); border-bottom: 1px solid var(--border, rgba(127,127,127,.22)); }
  .space-conflict p { margin: .2rem 0 0; font-size: .85rem; }
  .space-conflict-actions { display: flex; gap: .5rem; flex-wrap: wrap; }
  .space-editor-error { padding: 0 1rem; color: var(--danger, #b33); }
  .space-editor-empty { margin: auto; color: var(--text-muted, #888); text-align: center; }
  .space-editor-empty h1 { margin: 0 0 .3rem; font-size: 1.05rem; }
  .space-editor-empty p { margin: 0; font-size: .8rem; }
  @media (max-width: 800px) {
    .space-editor-panes { grid-template-columns: 1fr; grid-template-rows: minmax(16rem, 1fr) minmax(16rem, 1fr); }
    .space-conflict { align-items: flex-start; flex-direction: column; }
  }
</style>
