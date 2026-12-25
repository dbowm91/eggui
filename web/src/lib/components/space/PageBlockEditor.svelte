<script lang="ts">
  import { untrack } from 'svelte';
  import { renderInlineMarkdown, renderMarkdown } from '../../markdown';
  import {
    parsePageBlocks,
    pageBlockSource,
    removePageBlock,
    replacePageBlock,
    type PageBlock,
    type PageBlockKind
  } from '../../page-blocks';
  import type { PageBlockType } from '../../page-block-types';
  import PageBody from './PageBody.svelte';
  import PageBlockMenu from './PageBlockMenu.svelte';
  import PageBlockTypeMenu from './PageBlockTypeMenu.svelte';
  import PageEditableText from './PageEditableText.svelte';

  /**
   * The document surface.
   *
   * The owner reads the page as formatted blocks and writes into the blocks
   * themselves. The Markdown is produced behind the scenes, so the stored body
   * stays the format the page is saved, exported and sent in.
   */
  let {
    body = '',
    disabled = false,
    readOnlyChecks = false,
    pageId = '',
    agentWriting = false,
    /** The lines above this block's text, so a checklist item addresses its line in the page. */
    lineOffset = 0,
    onBodyChange,
    onChatAboutPrompt,
    onEditingChange
  }: {
    body?: string;
    disabled?: boolean;
    readOnlyChecks?: boolean;
    pageId?: string;
    agentWriting?: boolean;
    lineOffset?: number;
    onBodyChange: (value: string) => void;
    onChatAboutPrompt?: (promptText: string) => void;
    onEditingChange?: (block: PageBlock | null) => void;
  } = $props();

  /** The body the editor is writing into, so two edits in one tick do not lose each other. */
  let draftBody = $state(untrack(() => body));
  /** The body the editor produced last, so the model does not overwrite it with an older value. */
  let appliedBody = '';
  /** The block a new block waits behind, while the owner writes it. */
  let pendingAfter = $state<number | null>(null);
  let pendingInline = $state('');
  let pendingKind = $state<PageBlockKind>('paragraph');
  /** The block that should take the focus, the way a new block does in an editor. */
  let autofocusPosition = $state<number | null>(null);
  /** The body and pending state captured when the focused block started editing. */
  let editOrigin: { position: number; body: string; pending: boolean } | null = null;

  $effect(() => {
    if (body === appliedBody) return;
    draftBody = body;
    appliedBody = body;
  });

  function applyBody(next: string): void {
    draftBody = next;
    appliedBody = next;
    onBodyChange(next);
  }

  const TYPE_TARGETS: Record<PageBlockType, { kind: PageBlockKind; level?: number; checked?: boolean }> = {
    text: { kind: 'paragraph' },
    heading1: { kind: 'heading', level: 1 },
    heading2: { kind: 'heading', level: 2 },
    heading3: { kind: 'heading', level: 3 },
    bulleted: { kind: 'bulleted' },
    numbered: { kind: 'numbered' },
    checklist: { kind: 'checklist', checked: false },
    quote: { kind: 'quote' }
  };

  /** The type the menu shows as the current one. */
  function currentType(block: PageBlock): PageBlockType {
    if (block.kind === 'heading') {
      if (block.level === 1) return 'heading1';
      if (block.level === 2) return 'heading2';
      if (block.level === 3) return 'heading3';
      return 'text';
    }
    if (block.kind === 'bulleted') return 'bulleted';
    if (block.kind === 'numbered') return 'numbered';
    if (block.kind === 'checklist') return 'checklist';
    if (block.kind === 'quote') return 'quote';
    return 'text';
  }

  /** The blocks the body holds right now, so one edit cannot race the next. */
  const live = $derived(parsePageBlocks(draftBody));

  /** The blocks the document draws. Every heading starts a section, so the section draws it. */
  const documentBlocks = $derived(live.filter(block => block.kind !== 'heading'));

  /** The blocks the editor draws, with the block the owner is writing waiting in. */
  const rendered = $derived.by(() => {
    if (pendingAfter === null) return documentBlocks;
    const at = Math.min(pendingAfter + 1, documentBlocks.length);
    const waiting: PageBlock = {
      index: at,
      kind: pendingKind,
      level: null,
      inline: pendingInline,
      text: pendingInline,
      checked: pendingKind === 'checklist' ? false : null,
      source: '',
      before: '',
      after: '',
      startOffset: -1,
      endOffset: -1,
      line: -1,
      endLine: -1,
      marker: null
    };
    return [...documentBlocks.slice(0, at), waiting, ...documentBlocks.slice(at)];
  });

  /** Whether the block at this position is the one that is waiting to be written. */
  function isPending(position: number): boolean {
    return pendingAfter !== null && position === pendingAfter + 1;
  }

  /**
   * The blocks the body holds right now.
   *
   * A handler re-reads the body instead of trusting the block it was drawn
   * with, so a keystroke that lands before the editor re-renders still writes
   * into the block the owner is in.
   */
  function blocksNow(): PageBlock[] {
    return parsePageBlocks(draftBody).filter(block => block.kind !== 'heading');
  }

  function blockSource(block: PageBlock, inline: string): string {
    return pageBlockSource(block.kind, inline, {
      level: block.level ?? undefined,
      checked: block.checked ?? undefined,
      marker: block.marker
    });
  }

  function commitBlock(position: number, inline: string): void {
    if (disabled) return;
    const block = blocksNow()[position];
    if (!block) return;
    const source = blockSource(block, inline);
    if (source === block.source) return;
    applyBody(replacePageBlock(draftBody, block, source));
  }

  function changeType(position: number, type: PageBlockType): void {
    if (disabled) return;
    const block = blocksNow()[position];
    if (!block) return;
    const target = TYPE_TARGETS[type];
    const source = pageBlockSource(target.kind, block.inline, {
      level: target.level,
      checked: target.checked,
      marker: null
    });
    if (source === block.source) return;
    applyBody(replacePageBlock(draftBody, block, source));
  }

  /**
   * The owner pressed Enter: the block keeps the text before the caret and a
   * new block waits behind it for the text after the caret.
   */
  function splitBlock(position: number, before: string, after: string): void {
    if (disabled) return;
    const block = blocksNow()[position];
    if (!block) return;
    let next = draftBody;
    const source = blockSource(block, before);
    if (source !== block.source) next = replacePageBlock(next, block, source);
    pendingAfter = position;
    pendingInline = after;
    pendingKind = block.kind === 'bulleted' || block.kind === 'numbered' || block.kind === 'checklist'
      ? block.kind
      : 'paragraph';
    applyBody(next);
    autofocusPosition = position + 1;
  }

  /** The owner wrote into the block that was waiting: it becomes a block of the body. */
  function commitPending(waitingPosition: number, inline: string): void {
    // The waiting block sits behind the block the owner pressed Enter in.
    const anchor = blocksNow()[waitingPosition - 1];
    if (!anchor) {
      pendingAfter = null;
      return;
    }
    const source = pageBlockSource(pendingKind, inline, {
      checked: pendingKind === 'checklist' ? false : undefined,
      marker: null
    });
    pendingAfter = null;
    pendingInline = '';
    applyBody(insertAfter(draftBody, anchor, source));
  }

  /**
   * Insert a block directly after the given block.
   *
   * A paragraph, a heading and a quote each need a blank line before them,
   * and a list item needs one line break, so the new block is its own block
   * rather than a second line of the block above it.
   */
  function insertAfter(value: string, block: PageBlock, source: string): string {
    const newline = value.includes('\r\n') ? '\r\n' : '\n';
    const rest = value.slice(block.endOffset);
    const list = block.kind === 'bulleted' || block.kind === 'numbered' || block.kind === 'checklist';
    const lead = list && rest.startsWith(newline) ? newline : newline + newline;
    return value.slice(0, block.endOffset) + lead + source + rest;
  }

  function insertBelow(position: number): void {
    if (disabled) return;
    pendingAfter = position;
    pendingInline = '';
    pendingKind = 'paragraph';
    autofocusPosition = position + 1;
  }

  function duplicateBlock(position: number): void {
    if (disabled) return;
    const block = blocksNow()[position];
    if (!block) return;
    applyBody(insertAfter(draftBody, block, block.source));
  }

  function deleteBlock(position: number): void {
    if (disabled) return;
    const block = blocksNow()[position];
    if (!block) return;
    // Leaving the line empty keeps the blocks around it apart, so deleting a
    // paragraph does not join the two paragraphs beside it.
    applyBody(replacePageBlock(draftBody, block, ''));
  }

  function blockLabel(block: PageBlock): string {
    return block.text || 'Empty block';
  }

  /** The visible marker of a numbered item, taken from its Markdown marker. */
  function blockNumber(block: PageBlock): string {
    return (block.marker ?? '').trim();
  }

  function blockHtml(block: PageBlock): string {
    return renderInlineMarkdown(block.inline);
  }

  /** One commit handler for every text block. */
  function commit(position: number, inline: string): void {
    if (isPending(position)) commitPending(position, inline);
    else commitBlock(position, inline);
  }

  function beginEditing(position: number, block: PageBlock): void {
    editOrigin = { position, body: draftBody, pending: isPending(position) };
    onEditingChange?.(block);
  }

  function endEditing(): void {
    editOrigin = null;
    onEditingChange?.(null);
  }

  /** Escape restored this block's original body and any pending block is dropped. */
  function cancelEditing(position: number): void {
    const origin = editOrigin;
    editOrigin = null;
    if (origin?.pending) {
      pendingAfter = null;
      pendingInline = '';
      autofocusPosition = null;
    }
    if (origin && origin.position === position && draftBody !== origin.body) {
      applyBody(origin.body);
    }
    onEditingChange?.(null);
  }
</script>

<div class="page-blocks">
  {#each rendered as block, position (position)}
    <div
      class="page-block"
      class:page-block--bulleted={block.kind === 'bulleted'}
      class:page-block--numbered={block.kind === 'numbered'}
      data-page-block={position}
      data-block-start={block.startOffset >= 0 ? block.startOffset : undefined}
    >
      <div class="page-block-controls">
        <PageBlockTypeMenu
          kind={currentType(block)}
          disabled={disabled}
          label={'Change the type of ' + blockLabel(block)}
          onChoose={type => changeType(position, type)}
        />
        <PageBlockMenu
          disabled={disabled}
          label={'Actions for ' + blockLabel(block)}
          onInsertBelow={() => insertBelow(position)}
          onDuplicate={() => duplicateBlock(position)}
          onDelete={() => deleteBlock(position)}
        />
      </div>
      {#if block.kind === 'checklist'}
        <div class="page-block-checklist">
          <!-- The input is the target and the mark beside it is
               painted, so a phone shows a small box in a 44 pixel target
               rather than a native 44 pixel tick. -->
          <span class="page-task">
            <input
              type="checkbox"
              class="page-task-item"
              data-task-line={block.line + lineOffset}
              checked={block.checked === true}
              disabled={disabled || readOnlyChecks}
              aria-label={blockLabel(block)}
            />
            <span class="page-task-mark" aria-hidden="true"></span>
          </span>
          <PageEditableText
            tag="span"
            class="page-block-text page-block-checklist-text"
            html={blockHtml(block)}
            editable={!disabled}
            textbox={true}
            label={blockLabel(block)}
            placeholder="Write a task"
            autofocus={autofocusPosition === position}
            oncommit={inline => commit(position, inline)}
            onsplit={(before, after) => splitBlock(position, before, after)}
            onremove={() => deleteBlock(position)}
            onfocus={() => beginEditing(position, block)}
            oncancel={() => cancelEditing(position)}
            onblur={() => endEditing()}
          />
        </div>
      {:else if block.kind === 'quote'}
        <PageEditableText
          tag="blockquote"
          class="page-block-text page-block-quote"
          html={blockHtml(block)}
          editable={!disabled}
          textbox={true}
          label={blockLabel(block)}
          placeholder="Write a quote"
          autofocus={autofocusPosition === position}
          oncommit={inline => commit(position, inline)}
          onsplit={(before, after) => splitBlock(position, before, after)}
          onremove={() => deleteBlock(position)}
          onfocus={() => beginEditing(position, block)}
          oncancel={() => cancelEditing(position)}
          onblur={() => endEditing()}
        />
      {:else if block.kind === 'bulleted' || block.kind === 'numbered'}
        <div class="page-block-row">
          <span class="page-block-marker" aria-hidden="true">{block.kind === 'numbered' ? blockNumber(block) : '•'}</span>
        <PageEditableText
          tag="p"
          class="page-block-text"
          html={blockHtml(block)}
          editable={!disabled}
          textbox={true}
          label={blockLabel(block)}
          placeholder="Write a list item"
          autofocus={autofocusPosition === position}
          oncommit={inline => commit(position, inline)}
          onsplit={(before, after) => splitBlock(position, before, after)}
          onremove={() => deleteBlock(position)}
          onfocus={() => beginEditing(position, block)}
          oncancel={() => cancelEditing(position)}
          onblur={() => endEditing()}
        />
        </div>
      {:else if block.kind === 'paragraph'}
        <PageEditableText
          tag="p"
          class="page-block-text"
          html={blockHtml(block)}
          editable={!disabled}
          textbox={true}
          label={blockLabel(block)}
          placeholder="Write something"
          autofocus={autofocusPosition === position}
          oncommit={inline => commit(position, inline)}
          onsplit={(before, after) => splitBlock(position, before, after)}
          onremove={() => deleteBlock(position)}
          onfocus={() => beginEditing(position, block)}
          oncancel={() => cancelEditing(position)}
          onblur={() => endEditing()}
        />
      {:else if block.kind === 'divider'}
        <hr class="page-block-divider" />
      {:else if block.kind === 'code' || block.kind === 'table'}
        <div class="page-block-plain markdown">{@html renderMarkdown(block.source)}</div>
      {:else}
        <PageBody
          body={block.source}
          {pageId}
          sectionKey={'block-' + position}
          {agentWriting}
          readOnlyChecks={readOnlyChecks}
          onChatAboutPrompt={prompt => onChatAboutPrompt?.(prompt)}
        />
      {/if}
    </div>
  {/each}
</div>

<style>
  .page-blocks { min-width: 0; }
  .page-block { position: relative; min-width: 0; }
  /* The controls grow towards the margin, so the box never covers the text
     it acts on however wide the gutter is. */
  .page-block-controls {
    position: absolute;
    top: .05rem;
    right: calc(100% + .3rem);
    display: flex;
    align-items: center;
    gap: .05rem;
    opacity: 0;
    transition: opacity .12s ease;
  }
  .page-block:hover .page-block-controls,
  .page-block:focus-within .page-block-controls { opacity: 1; }
  /* The text element belongs to PageEditableText, so its classes are global
     to this component and stay contained inside the block surface. */
  .page-blocks { font-size: var(--fs-lg); line-height: 1.7; }
  .page-blocks :global(.page-block-text) { margin: 0 0 .7rem; min-width: 0; overflow-wrap: anywhere; }
  .page-blocks :global(.page-block-quote) { margin: .2rem 0 .7rem; padding-left: .8rem; border-left: 3px solid var(--border, rgba(127,127,127,.28)); color: var(--text-muted, inherit); }
  .page-block-row { display: flex; align-items: baseline; gap: .4rem; min-width: 0; }
  .page-block-row :global(.page-block-text) { flex: 1; min-width: 0; }
  .page-block-marker { flex: 0 0 auto; min-width: 1.15rem; color: var(--text-muted, #888); font-variant-numeric: tabular-nums; text-align: right; }
  .page-block-checklist { display: flex; align-items: flex-start; gap: .45rem; margin: 0 0 .45rem; min-width: 0; }
  /* The checklist target keeps the house sizes in the shared
     .page-task rules: the 24 pixel WCAG 2.5.8 minimum on the desktop and
     the 44 pixel phone target, with the mark painted small inside it. The
     mark sits on the first line of the task rather than in the middle of
     the target, so it reads as the box of that line. */
  .page-block-checklist :global(.page-task) { margin-right: 0; }
  .page-blocks :global(.page-block-checklist-text) { flex: 1; margin: 0; }
  .page-block-divider { margin: 1rem 0; border: 0; border-top: 1px solid var(--border, rgba(127,127,127,.22)); }
  .page-block-plain { margin: 0 0 .7rem; overflow-wrap: anywhere; }
  @media (max-width: 639px) {
    /* On a phone there is no hover, so the controls appear when
       the owner is in the block rather than on every block at once. They
       keep the gutter beside the text, so a block no longer carries an
       empty row for controls nobody can see. */
    .page-block-controls { flex-direction: column; align-items: center; gap: .1rem; }
  }
</style>
