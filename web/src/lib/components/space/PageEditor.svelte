<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { ChevronDown, ChevronRight, PanelRight } from '@lucide/svelte';
  import { renderInlineMarkdown } from '../../markdown';
  import { applyInlineLink, editableFromSelection, toggleInlineFormat, type InlineFormat } from '../../inline-format';
  import { parsePageBlocks, pageBlockSource, type PageBlock } from '../../page-blocks';
  import type { PageBlockType } from '../../page-block-types';
  import { pageTaskItemText } from '../../page-task-items';
  import type { LibraryAsset } from '../../api';
  import type { PageDetail } from '../../space-api';
  import type { PageTreeNode } from '../../space-state.svelte';
  import { deleteSection, duplicateSection, moveSection, sectionAnchor, splitPageSections, type PageSection } from '../../page-sections';
  import Button from '../ui/Button.svelte';
  import PageSectionMenu from './PageSectionMenu.svelte';
  import PageBlockEditor from './PageBlockEditor.svelte';
  import PageBlockTypeMenu from './PageBlockTypeMenu.svelte';
  import PageEditableText from './PageEditableText.svelte';
  import PageFormatBar from './PageFormatBar.svelte';
  import PageInsertMenu from './PageInsertMenu.svelte';
  import {
    insertBlockOverSelection,
    insertReplacingSelection,
    isBlockInsertItem,
    type PageAssetReference,
    type PageInsertChoice
  } from './page-insert-content';

  /**
   * The page is a document.
   *
   * The owner reads the page and writes into the same surface. The Markdown
   * stays the stored format, but it lives behind the scenes in a mirror that
   * the owner never sees, so the body keeps one string with one writer.
   */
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
    detailsOpen = false,
    onTitleChange,
    onBodyChange,
    onSave,
    onReload,
    onCopyDraft,
    onChatAboutPrompt,
    onCreateAssetReference,
    onToggleChecklist,
    onAskForChange,
    onToggleDetails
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
    /** The page details drawer is open. */
    detailsOpen?: boolean;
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
    /** A prompt card in the page was activated. */
    onChatAboutPrompt?: (promptText: string) => void;
    /** Create the page_assets reference for an inserted image; false refuses the insert. */
    onCreateAssetReference?: (reference: PageAssetReference) => boolean | Promise<boolean>;
    /** Check or uncheck one checklist item of the saved page. */
    onToggleChecklist?: (line: number, checked: boolean, expectText: string) => boolean | Promise<boolean>;
    /** Ask the agent for a change to one section. */
    onAskForChange?: (heading: string, trigger?: HTMLElement | null) => void;
    /** Open or close the page details drawer. */
    onToggleDetails?: () => void;
  } = $props();

  let editorTextarea = $state<HTMLTextAreaElement | null>(null);
  let titleTextarea = $state<HTMLTextAreaElement | null>(null);
  let documentPane = $state<HTMLElement | null>(null);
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
  /** The block the owner is writing in, so an insert lands where they are. */
  let editingBlock = $state<PageBlock | null>(null);

  const sections = $derived(splitPageSections(body));
  const blocks = $derived(parsePageBlocks(body));

  /**
   * The section that owns a block.
   *
   * A block belongs to the smallest section that holds it, so a heading and
   * the text under it stay in one section and a nested section keeps its own.
   */
  const sectionOfBlock = $derived.by(() => {
    const map = new Map<number, PageSection>();
    for (const block of blocks) {
      let owner: PageSection | null = null;
      for (const section of sections) {
        if (block.startOffset < section.startOffset || block.startOffset >= section.endOffset) continue;
        if (!owner || section.endOffset - section.startOffset < owner.endOffset - owner.startOffset) owner = section;
      }
      if (owner) map.set(block.index, owner);
    }
    return map;
  });

  function headingBlock(section: PageSection): PageBlock | null {
    if (section.headingKey === null) return null;
    return blocks.find(block => block.kind === 'heading' && block.startOffset === section.startOffset) ?? null;
  }

  const TYPE_TARGETS: Record<PageBlockType, { kind: 'paragraph' | 'heading' | 'bulleted' | 'numbered' | 'checklist' | 'quote'; level?: number; checked?: boolean }> = {
    text: { kind: 'paragraph' },
    heading1: { kind: 'heading', level: 1 },
    heading2: { kind: 'heading', level: 2 },
    heading3: { kind: 'heading', level: 3 },
    bulleted: { kind: 'bulleted' },
    numbered: { kind: 'numbered' },
    checklist: { kind: 'checklist', checked: false },
    quote: { kind: 'quote' }
  };

  function headingType(section: PageSection): PageBlockType {
    if (section.level === 1) return 'heading1';
    if (section.level === 2) return 'heading2';
    if (section.level === 3) return 'heading3';
    return 'text';
  }

  function headingHtml(section: PageSection): string {
    return renderInlineMarkdown(section.headingText ?? '');
  }

  /** Replace the heading of a section, keeping the line break it ends with. */
  function replaceHeading(section: PageSection, content: string): void {
    const current = body.slice(section.startOffset, section.bodyStart);
    const newline = current.includes('\r\n') ? '\r\n' : '\n';
    const tail = current.endsWith('\n') ? newline : '';
    onBodyChange(body.slice(0, section.startOffset) + content + tail + body.slice(section.bodyStart));
  }

  function commitHeading(section: PageSection, inline: string): void {
    if (disabled) return;
    const heading = '#'.repeat(section.level ?? 1) + ' ' + inline;
    const current = body.slice(section.startOffset, section.bodyStart).replace(/\r?\n$/, '');
    // Leaving a heading unchanged must not rewrite the page: a rewrite would
    // redraw the document under the owner and take the focus with it.
    if (current === heading) return;
    replaceHeading(section, heading);
  }

  function changeHeadingType(section: PageSection, type: PageBlockType): void {
    if (disabled) return;
    const target = TYPE_TARGETS[type];
    const inline = section.headingText ?? '';
    if (target.kind === 'heading') {
      replaceHeading(section, '#'.repeat(target.level ?? 1) + ' ' + inline);
      return;
    }
    replaceHeading(section, pageBlockSource(target.kind, inline, { checked: target.checked, marker: null }));
  }

  /** The owner pressed Enter in a heading: the heading keeps the text before the caret. */
  function splitHeading(section: PageSection, before: string, after: string): void {
    if (disabled) return;
    const heading = '#'.repeat(section.level ?? 1) + ' ' + before;
    const tail = after ? after + '\n' : '';
    onBodyChange(body.slice(0, section.startOffset) + heading + '\n' + tail + body.slice(section.bodyStart));
  }

  function openInsertMenu(event?: Event): void {
    const target = event?.currentTarget;
    if (target instanceof HTMLElement) insertAnchor = target;
    // The insert lands where the owner is writing, or at the end of the page.
    insertSelection = editingBlock
      ? { start: editingBlock.endOffset, end: editingBlock.endOffset }
      : undefined;
    insertOpen = true;
  }

  function closeInsertMenu(): void {
    insertOpen = false;
    insertSelection = undefined;
  }

  /**
   * The mirror is the storage, not a surface.
   *
   * It holds the body the page saves, exports and sends, so the body stays
   * one string with one writer. The owner's caret lives in the document,
   * where they write, so the mirror has no place of its own to keep.
   */
  function handleMirrorInput(event: Event): void {
    const target = event.currentTarget as HTMLTextAreaElement;
    onBodyChange(target.value);
  }

  /**
   * The text a section owns.
   *
   * A section draws only its own text: a nested heading starts a section of its
   * own, so the slice ends where the first child begins. That keeps a block in
   * one place on the page instead of drawing the page once per section.
   */
  function sectionSlice(section: PageSection): { start: number; end: number; value: string } {
    if (section.headingKey === null) {
      const first = sections.find(candidate => candidate.headingKey !== null);
      const end = first ? first.startOffset : body.length;
      return { start: 0, end, value: body.slice(0, end) };
    }
    const children = childSections(section.headingKey);
    const end = children.length ? children[0].startOffset : section.endOffset;
    return { start: section.bodyStart, end, value: body.slice(section.bodyStart, end) };
  }

  /** The lines above a slice, so a checklist item addresses its line in the page. */
  function sectionLineOffset(start: number): number {
    let lines = 0;
    for (let index = 0; index < start && index < body.length; index += 1) {
      if (body[index] === '\n') lines += 1;
    }
    return lines;
  }

  /** Write a section's own text back into the page, leaving the rest untouched. */
  function changeSectionBody(section: PageSection, next: string): void {
    const { start, end } = sectionSlice(section);
    if (next === body.slice(start, end)) return;
    onBodyChange(body.slice(0, start) + next + body.slice(end));
  }

  /** Format the selected words, so the owner never types Markdown for bold or italic. */
  function applyFormat(format: InlineFormat): void {
    if (disabled) return;
    const root = editableFromSelection();
    if (!root) return;
    if (!toggleInlineFormat(format)) return;
    // The DOM changed under the owner, so the block commits the formatting the
    // same way it commits a keystroke.
    root.dispatchEvent(new Event('input', { bubbles: true }));
  }

  /** Link the selected words. The owner types an address, never Markdown. */
  function applyLink(): void {
    if (disabled) return;
    const root = editableFromSelection();
    if (!root) return;
    const address = window.prompt('Link address');
    if (!address) return;
    if (!applyInlineLink(address)) return;
    root.dispatchEvent(new Event('input', { bubbles: true }));
  }

  function handleEditorKeydown(event: KeyboardEvent) {
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 's') {
      event.preventDefault();
      event.stopPropagation();
      onSave();
    }
  }

  /**
   * Put the caret in the block that starts at the given offset.
   *
   * The insert menu writes into the body, so the owner keeps writing in the
   * document instead of in the mirror behind it.
   */
  function focusBlockAt(offset: number, source: string): void {
    const live = parsePageBlocks(source);
    let target: PageBlock | null = null;
    for (const block of live) {
      if (block.startOffset <= offset && (!target || block.startOffset > target.startOffset)) target = block;
    }
    if (!target) return;
    void tick().then(() => {
      const element = document.querySelector<HTMLElement>(
        '[data-block-start="' + target.startOffset + '"] [contenteditable="true"]'
      );
      if (!element) return;
      element.focus();
      const range = document.createRange();
      range.selectNodeContents(element);
      range.collapse(false);
      const selection = window.getSelection();
      selection?.removeAllRanges();
      selection?.addRange(range);
    });
  }

  function applyInsertChoice(choice: PageInsertChoice): number {
    const selection = choice.selection;
    const edit = isBlockInsertItem(choice.id)
      ? insertBlockOverSelection(body, choice.markdown, selection.start, selection.end)
      : insertReplacingSelection(body, choice.markdown, selection.start, selection.end);
    onBodyChange(edit.value);
    focusBlockAt(selection.start, edit.value);
    return edit.caret;
  }

  function handleChecklistClick(event: MouseEvent): void {
    void toggleChecklistItem(event);
  }

  async function toggleChecklistItem(event: MouseEvent): Promise<void> {
    const target = event.target;
    if (!(target instanceof HTMLInputElement)) return;
    if (!target.matches('input.page-task-item')) return;
    if (!documentPane?.contains(target)) return;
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

  function sectionForKey(source: string, key: string): PageSection | undefined {
    return splitPageSections(source).find(section => section.headingKey === key);
  }

  function sectionTitle(section: PageSection): string {
    return section.headingText ?? 'Untitled section';
  }

  function normalizeTitle(value: string): string {
    return value.replace(/[\r\n]+/g, ' ');
  }

  function resizeTitle(): void {
    if (!titleTextarea) return;
    titleTextarea.style.height = 'auto';
    titleTextarea.style.height = titleTextarea.scrollHeight + 'px';
  }

  function handleTitleInput(event: Event): void {
    const textarea = event.currentTarget as HTMLTextAreaElement;
    const current = textarea.value;
    const normalized = normalizeTitle(current).slice(0, 160);
    if (normalized !== current) {
      const cursor = Math.min(normalizeTitle(current.slice(0, textarea.selectionStart)).length, normalized.length);
      textarea.value = normalized;
      textarea.setSelectionRange(cursor, cursor);
    }
    onTitleChange(normalized);
    resizeTitle();
  }

  function handleTitleKeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter') event.preventDefault();
  }

  function handleTitlePaste(event: ClipboardEvent): void {
    const pasted = event.clipboardData?.getData('text/plain');
    if (pasted === undefined || !titleTextarea) return;
    event.preventDefault();
    const start = titleTextarea.selectionStart;
    const end = titleTextarea.selectionEnd;
    const prefix = normalizeTitle(titleTextarea.value.slice(0, start));
    const suffix = normalizeTitle(titleTextarea.value.slice(end));
    const insertion = normalizeTitle(pasted).slice(0, Math.max(0, 160 - prefix.length - suffix.length));
    const nextTitle = prefix + insertion + suffix;
    const cursor = prefix.length + insertion.length;
    titleTextarea.value = nextTitle;
    titleTextarea.setSelectionRange(cursor, cursor);
    onTitleChange(nextTitle);
    resizeTitle();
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
    const scroll = documentPane?.scrollTop ?? 0;
    foldedKeys = foldedKeys.includes(key) ? foldedKeys.filter(value => value !== key) : [...foldedKeys, key];
    void tick().then(() => {
      if (documentPane) documentPane.scrollTop = scroll;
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
    const nextBody = body.slice(0, insertionAt) + insertion + body.slice(insertionAt);
    onBodyChange(nextBody);
    actionMessage = 'Inserted “' + titleText + '”.';
    focusBlockAt(insertionAt + prefix.length, nextBody);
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
      documentPane?.scrollTo?.({ top: 0, left: 0, behavior: 'auto' });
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
      documentPane?.scrollTo?.({ top: 0, left: 0, behavior: 'auto' });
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
    void title;
    resizeTitle();
  });

  $effect(() => {
    const id = page?.id;
    if (!id || anchoredPageId === id) return;
    anchoredPageId = id;
    void tick().then(() => followSectionAnchor());
  });

  onMount(() => {
    window.addEventListener('resize', resizeTitle);
    const titleObserver = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(resizeTitle);
    if (documentPane) titleObserver?.observe(documentPane);
    void tick().then(resizeTitle);
    return () => {
      window.removeEventListener('resize', resizeTitle);
      titleObserver?.disconnect();
      if (anchorTimer !== null) window.clearTimeout(anchorTimer);
    };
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
      <PageFormatBar {disabled} onFormat={applyFormat} onLink={applyLink} />
      <div class="space-editor-save">
        <button
          type="button"
          class="btn btn--secondary btn--sm"
          aria-haspopup="menu"
          aria-expanded={insertOpen}
          disabled={disabled}
          onclick={openInsertMenu}
        >Insert</button>
        {#if onToggleDetails}
          <button
            type="button"
            class="btn btn--secondary btn--sm space-editor-details"
            aria-label={detailsOpen ? 'Hide details' : 'Details'}
            aria-expanded={detailsOpen}
            onclick={() => onToggleDetails()}
          >
            <!-- On a phone the control is a glyph, so the head
                 stays one row and the words stay for the desktop. -->
            <PanelRight size={14} aria-hidden="true" class="space-editor-details-icon" />
            <span class="space-editor-details-text">{detailsOpen ? 'Hide details' : 'Details'}</span>
          </button>
        {/if}
        <span class="space-save-status" role="status">{dirty ? 'Unsaved changes' : 'Saved'}</span>
        <Button variant="primary" size="sm" disabled={disabled || !dirty || saving} onclick={onSave}>{saving ? 'Saving…' : 'Save'}</Button>
      </div>
    </header>
    {#if pendingProposalCount > 0}
      <!-- The page says that a proposal is waiting and opens the
           drawer that holds it, so the inbox is reachable without hunting. -->
      <div class="space-proposal-notice">
        <p role="status">{pendingProposalCount} pending {pendingProposalCount === 1 ? 'proposal needs' : 'proposals need'} review. Your editor has not been reloaded.</p>
        {#if onToggleDetails}
          <Button variant="secondary" size="sm" onclick={() => onToggleDetails()}>Review</Button>
        {/if}
      </div>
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
    <div class="space-document" bind:this={documentPane}>
      <label class="sr-only" for="space-page-title">Page title</label>
      <textarea
        id="space-page-title"
        class="space-document-title"
        value={title}
        rows="1"
        maxlength="160"
        aria-label="Page title"
        disabled={disabled}
        bind:this={titleTextarea}
        oninput={handleTitleInput}
        onkeydown={handleTitleKeydown}
        onpaste={handleTitlePaste}
      ></textarea>
      {#if sections.some(section => section.headingKey !== null)}
        {#if sections[0]?.headingKey === null}
          {@render renderBody(sections[0])}
        {/if}
        {#each sections.filter(section => section.headingKey !== null && section.parentHeadingKey === null) as section, index (index)}
          {@render renderSection(section)}
        {/each}
      {:else}
        {@render renderBody(sections[0])}
      {/if}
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
      restoreFocus={false}
      onOpenChange={open => { insertOpen = open; if (!open) insertSelection = undefined; }}
      onChoose={applyInsertChoice}
      onCreateImageReference={reference => (onCreateAssetReference ? onCreateAssetReference(reference) : false)}
    />
    <!-- The Markdown stays the stored format, but the owner never
         sees it. The mirror keeps the body one string with one writer, and the
         gates that address the editor still find it. -->
    <textarea
      class="space-editor-mirror"
      bind:this={editorTextarea}
      aria-label="Markdown editor"
      tabindex="-1"
      spellcheck="false"
      value={body}
      disabled={disabled}
      oninput={handleMirrorInput}
      onkeydown={handleEditorKeydown}
    ></textarea>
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
  {@const folded = foldedKeys.includes(key)}
  <article
    class="page-section-preview"
    class:is-anchor-highlight={anchorHighlightKey === key}
    data-section-key={key}
    id={sectionAnchor(key)}
  >
    <header class="page-section-heading-row">
      <div class="page-section-heading-copy">
        <PageEditableText
          tag={'h' + (section.level ?? 1)}
          class="page-section-heading"
          html={headingHtml(section)}
          editable={!disabled}
          label={sectionTitle(section)}
          oncommit={inline => commitHeading(section, inline)}
          onsplit={(before, after) => splitHeading(section, before, after)}
          onremove={() => handleDelete(key)}
        />
      </div>
      <div class="page-section-tools">
      <PageBlockTypeMenu
        kind={headingType(section)}
        disabled={disabled}
        label={'Change the type of ' + sectionTitle(section)}
        onChoose={type => changeHeadingType(section, type)}
      />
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
        onOpenChange={open => {
          // A press that moved a section is a drag, not a click: its release
          // must not open a menu over the page it just moved.
          if (open && suppressNextHandleClick) return;
          openMenuKey = open ? key : openMenuKey === key ? null : openMenuKey;
        }}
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
      </div>
    </header>
    <div class="page-section-body" id={'page-section-body-' + sectionAnchor(key)} hidden={folded}>
      {#if children.length}
        {@render renderBody(section)}
        {#each children as child, index (index)}
          {@render renderSection(child)}
        {/each}
      {:else}
        {@render renderBody(section)}
      {/if}
    </div>
  </article>
{/snippet}

{#snippet renderBody(section: PageSection)}
  {@const slice = sectionSlice(section)}
  <PageBlockEditor
    body={slice.value}
    {disabled}
    readOnlyChecks={dirty}
    pageId={page?.id ?? ''}
    lineOffset={sectionLineOffset(slice.start)}
    {agentWriting}
    onBodyChange={next => changeSectionBody(section, next)}
    onChatAboutPrompt={prompt => onChatAboutPrompt?.(prompt)}
    onEditingChange={block => (editingBlock = block ? { ...block, endOffset: slice.start + block.endOffset } : null)}
  />
{/snippet}

<style>
  /* The document shares the page surface: a tinted panel would box the page
     inside the page, which is the clutter the owner asked to lose. */
  .space-editor { position: relative; display: flex; flex-direction: column; min-width: 0; min-height: 0; height: 100%; }
  /* The head is a quiet row of controls, not a second title bar: the page
     title is the first line of the document. */
  .space-editor-head { display: flex; align-items: center; gap: .6rem; padding: .4rem .9rem .1rem; }
  .space-editor-save { display: flex; align-items: center; gap: .5rem; margin-left: auto; }
  /* The details control is words on the desktop and a glyph on a
     phone, so the head of the editor stays one row on a narrow screen. */
  .space-editor-details { display: inline-flex; align-items: center; gap: .3rem; }
  :global(.space-editor-details-icon) { display: none; }
  .space-save-status { color: var(--text-muted, #888); font-size: var(--fs-md); white-space: nowrap; }
  /* The inline padding is the block gutter: the block controls sit outside the
     text, so the column reads as a page rather than as a list of fields. */
  .space-document { flex: 1; min-height: 0; overflow: auto; padding: .4rem 4rem 4rem; }
  .space-document > :global(.page-blocks),
  .space-document > .page-section-preview,
  .space-document-title { width: min(100%, 42rem); margin-inline: auto; }
  /* The title is the document's own first line, in the reference's scale:
     the title, then a section heading, then the body. */
  .space-document-title {
    display: block;
    resize: none;
    overflow: hidden;
    overflow-wrap: anywhere;
    min-height: 1.15em;
    margin-top: .9rem;
    margin-bottom: .1rem;
    padding: 0 0 .1rem;
    border: 0;
    border-bottom: 1px solid transparent;
    color: inherit;
    background: transparent;
    font: inherit;
    font-size: var(--fs-4xl);
    font-weight: 700;
    letter-spacing: -.024em;
    line-height: 1.15;
  }
  .space-document-title:focus { border-bottom-color: var(--border, rgba(127,127,127,.3)); outline: none; }
  .page-section-preview { position: relative; min-width: 0; }
  .page-section-heading-row { display: flex; align-items: flex-start; gap: .3rem; min-width: 0; }
  .page-section-heading-copy { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  .space-document :global(.page-section-heading) { margin: 1.4rem 0 .3rem; }
  /* The reference scale — the title is the page, a section
     heading is a step below it, and the body is one step below that. */
  .space-document :global(h1.page-section-heading) { font-size: var(--fs-3xl); font-weight: 700; letter-spacing: -.018em; line-height: 1.25; }
  .space-document :global(h2.page-section-heading) { font-size: var(--fs-2xl); font-weight: 650; letter-spacing: -.01em; line-height: 1.3; }
  .space-document :global(h3.page-section-heading) { font-size: var(--fs-xl); font-weight: 650; line-height: 1.35; }
  /* The section controls stay out of the reading until the owner is in the
     section, so the page carries the document and nothing else. */
  .page-section-tools { display: flex; flex: 0 0 auto; align-items: center; gap: .05rem; opacity: 0; transition: opacity .12s ease; }
  .page-section-preview:hover .page-section-tools,
  .page-section-preview:focus-within .page-section-tools { opacity: 1; }
  .page-section-fold { display: inline-flex; flex: 0 0 auto; align-items: center; justify-content: center; width: 28px; height: 28px; padding: 0; border: 1px solid transparent; border-radius: .35rem; background: transparent; color: var(--muted, #888); cursor: pointer; }
  .page-section-fold:hover { background: var(--surface-raised, rgba(127,127,127,.12)); color: inherit; }
  .page-section-fold:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .page-section-body[hidden] { display: none; }
  .page-section-action-message { flex: 0 0 auto; margin: 0; padding: .35rem .9rem; color: var(--text, inherit); border-top: 1px solid var(--border, rgba(127,127,127,.16)); font-size: var(--fs-base); }
  .page-section-preview.is-anchor-highlight { border-radius: .35rem; background: color-mix(in srgb, var(--accent) 14%, transparent); box-shadow: 0 0 0 2px color-mix(in srgb, var(--accent) 55%, transparent); }
  .space-proposal-notice { display: flex; align-items: center; gap: .6rem; margin: 0; padding: .45rem .9rem; color: var(--text, inherit); background: color-mix(in srgb, #d9872e 12%, transparent); border-bottom: 1px solid var(--border, rgba(127,127,127,.22)); font-size: var(--fs-base); }
  .space-proposal-notice p { flex: 1; margin: 0; }
  .space-applied-notice { display: flex; justify-content: space-between; align-items: center; gap: .6rem; padding: .45rem .9rem; color: var(--text, inherit); background: color-mix(in srgb, #268b48 10%, transparent); border-bottom: 1px solid var(--border, rgba(127,127,127,.22)); font-size: var(--fs-base); }
  .space-conflict { display: flex; justify-content: space-between; align-items: center; gap: 1rem; padding: .75rem 1rem; color: var(--text, inherit); background: color-mix(in srgb, #d9872e 13%, transparent); border-bottom: 1px solid var(--border, rgba(127,127,127,.22)); }
  .space-conflict p { margin: .2rem 0 0; font-size: var(--fs-base); }
  .space-conflict-actions { display: flex; gap: .5rem; flex-wrap: wrap; }
  .space-editor-error { padding: 0 1rem; color: var(--danger, #b33); }
  .space-editor-empty { margin: auto; color: var(--text-muted, #888); text-align: center; }
  .space-editor-empty h1 { margin: 0 0 .3rem; font-size: var(--fs-xl); }
  .space-editor-empty p { margin: 0; font-size: var(--fs-base); }
  /* The mirror is the storage, not a surface: it keeps the body one string
     with one writer and stays out of the owner's way. */
  .space-editor-mirror {
    position: absolute;
    top: 0;
    left: 0;
    width: 240px;
    height: 80px;
    padding: 0;
    border: 0;
    opacity: 0;
    pointer-events: none;
    resize: none;
    color: transparent;
    background: transparent;
  }
  @media (max-width: 800px) {
    .space-conflict { align-items: flex-start; flex-direction: column; }
  }
  @media (max-width: 639px) {
    /* The gutter on the left is where the block controls live on
       a phone, so a block no longer carries an empty row for them. */
    .space-document { padding: .2rem 1rem 3rem 2.7rem; }
    /* The type ramp steps down on a phone, so the document's own sizes
       need no phone rule of their own. */
    .space-document-title { margin-top: .5rem; }
    /* The format bar and the essential actions have distinct rows, so the
       save controls stay together instead of wrapping into the format bar. */
    .space-editor-head { display: grid; grid-template-columns: minmax(0, 1fr); min-width: 0; gap: .35rem; padding: .35rem .5rem .1rem; }
    :global(.page-format-bar) { min-width: 0; max-width: 100%; overflow-x: auto; }
    .space-editor-save { justify-self: end; min-width: 0; max-width: 100%; flex-wrap: nowrap; gap: .35rem; margin-left: 0; }
    .space-save-status { font-size: var(--fs-md); }
    .space-editor-details-text { display: none; }
    :global(.space-editor-details-icon) { display: block; }
  }
</style>
