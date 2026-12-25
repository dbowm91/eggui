<script lang="ts">
  import { inlineMarkdownFromHtml } from '../../markdown';

  /**
   * One editable line of a block.
   *
   * The element shows formatted text and takes the owner's typing directly.
   * The browser owns the text while the owner types, so the element is only
   * filled from the model when the owner is not in it: that keeps the caret
   * where the owner left it while the model changes under the cursor.
   */
  let {
    tag = 'p',
    html = '',
    editable = true,
    textbox = false,
    label = '',
    placeholder = '',
    autofocus = false,
    class: className = '',
    oncommit,
    onsplit,
    oncancel,
    onremove,
    onfocus,
    onblur
  }: {
    tag?: string;
    html?: string;
    editable?: boolean;
    textbox?: boolean;
    label?: string;
    placeholder?: string;
    /** Take the focus when the element appears, the way a new block does. */
    autofocus?: boolean;
    class?: string;
    oncommit?: (inline: string) => void;
    /** The owner pressed Enter: the text before and after the caret. */
    onsplit?: (before: string, after: string) => void;
    oncancel?: () => void;
    /** The owner pressed Backspace in an empty block. */
    onremove?: () => void;
    onfocus?: () => void;
    onblur?: () => void;
  } = $props();

  let element = $state<HTMLElement | null>(null);
  let focused = $state(false);
  let initialHtml = '';
  let suppressBlurCommit = false;

  const plain = $derived(html.replace(/<[^>]*>/g, '').trim());

  $effect(() => {
    const node = element;
    const source = html;
    if (!node || focused) return;
    if (node.innerHTML !== source) node.innerHTML = source;
  });

  $effect(() => {
    const node = element;
    if (!node || !autofocus) return;
    if (document.activeElement === node) return;
    node.focus();
    placeCaretAtEnd(node);
  });

  function placeCaretAtEnd(node: HTMLElement): void {
    const range = document.createRange();
    range.selectNodeContents(node);
    range.collapse(false);
    const selection = window.getSelection();
    selection?.removeAllRanges();
    selection?.addRange(range);
  }

  function rangeHtml(range: Range): string {
    const holder = document.createElement('div');
    holder.appendChild(range.cloneContents());
    return holder.innerHTML;
  }

  /** The text of the block on each side of the caret. */
  function splitAtCaret(): { before: string; after: string } | null {
    const node = element;
    const selection = window.getSelection();
    if (!node || !selection || selection.rangeCount === 0) return null;
    const range = selection.getRangeAt(0);
    if (!node.contains(range.startContainer)) return null;
    const beforeRange = document.createRange();
    beforeRange.selectNodeContents(node);
    beforeRange.setEnd(range.startContainer, range.startOffset);
    const afterRange = document.createRange();
    afterRange.selectNodeContents(node);
    afterRange.setStart(range.endContainer, range.endOffset);
    return {
      before: inlineMarkdownFromHtml(rangeHtml(beforeRange)),
      after: inlineMarkdownFromHtml(rangeHtml(afterRange))
    };
  }

  function handleInput(): void {
    if (!element) return;
    oncommit?.(inlineMarkdownFromHtml(element.innerHTML));
  }

  function handleFocus(): void {
    initialHtml = element?.innerHTML ?? html;
    suppressBlurCommit = false;
    focused = true;
    onfocus?.();
  }

  function handleBlur(): void {
    if (!suppressBlurCommit && element) oncommit?.(inlineMarkdownFromHtml(element.innerHTML));
    suppressBlurCommit = false;
    focused = false;
    onblur?.();
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter' && !event.shiftKey) {
      event.preventDefault();
      const parts = splitAtCaret();
      if (parts && onsplit) onsplit(parts.before, parts.after);
      return;
    }
    if (event.key === 'Escape') {
      event.preventDefault();
      suppressBlurCommit = true;
      if (element) element.innerHTML = initialHtml;
      oncancel?.();
      element?.blur();
      if (focused) handleBlur();
      return;
    }
    if (event.key === 'Backspace' && element && !element.textContent?.trim()) {
      event.preventDefault();
      onremove?.();
    }
  }
</script>

<svelte:element
  this={tag}
  bind:this={element}
  class={className}
  class:is-empty={plain === ''}
  contenteditable={editable ? 'true' : 'false'}
  role={textbox && editable ? 'textbox' : undefined}
  aria-label={label || undefined}
  aria-multiline={textbox && editable ? 'true' : undefined}
  data-placeholder={placeholder || undefined}
  spellcheck="true"
  oninput={handleInput}
  onfocus={handleFocus}
  onblur={handleBlur}
  onkeydown={handleKeydown}
></svelte:element>

<style>
  :global([contenteditable="true"]) { outline: none; }
  :global(.page-block-text.is-empty::before) {
    content: attr(data-placeholder);
    color: var(--text-muted, #888);
    pointer-events: none;
  }
</style>
