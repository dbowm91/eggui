/**
 * Inline formatting without Markdown.
 *
 * The owner selects words and presses a control, so the formatting lives in the
 * DOM and the Markdown is produced behind the scenes by the block serializer.
 * The work is a Range and a few elements, so it needs no editing library: a
 * dependency that owns the document would be a new external hard dependency.
 */

export type InlineFormat = 'bold' | 'italic' | 'code';

const TAGS: Record<InlineFormat, string> = {
  bold: 'strong',
  italic: 'em',
  code: 'code'
};

/**
 * Allow only http(s) links and scheme-less relative targets in page Markdown.
 *
 * Unsupported schemes (javascript:, data:, vbscript:, etc.) are rejected before
 * they ever reach stored Markdown; serialization unwraps them to their text.
 */
export function safeInlineLinkHref(raw: string): string | null {
  const href = raw.trim();
  if (!href || /[\u0000-\u001f\u007f]/.test(href)) return null;
  const scheme = href.match(/^([a-z][a-z0-9+.-]*):/i);
  if (!scheme) return href;
  const name = scheme[1].toLowerCase();
  return name === 'http' || name === 'https' ? href : null;
}

/** The editable element that holds the current selection. */
export function editableFromSelection(): HTMLElement | null {
  const selection = window.getSelection();
  if (!selection || selection.rangeCount === 0) return null;
  const range = selection.getRangeAt(0);
  const node = range.commonAncestorContainer;
  const element = node.nodeType === Node.ELEMENT_NODE ? (node as Element) : node.parentElement;
  return element?.closest<HTMLElement>('[contenteditable="true"]') ?? null;
}

/** The innermost element of this tag between the selection and its editable root. */
function enclosing(node: Node, tag: string, root: HTMLElement): HTMLElement | null {
  let current: Element | null = node.nodeType === Node.ELEMENT_NODE ? (node as Element) : node.parentElement;
  while (current && current !== root) {
    if (current.localName === tag) return current as HTMLElement;
    current = current.parentElement;
  }
  return null;
}

/** Take the selection over the given nodes, so the next press applies to the same words. */
function selectNodes(selection: Selection, nodes: Node[]): void {
  const range = document.createRange();
  range.setStartBefore(nodes[0]);
  range.setEndAfter(nodes[nodes.length - 1]);
  selection.removeAllRanges();
  selection.addRange(range);
}

/** Replace an element with its own content, so a second press takes the formatting off. */
function unwrap(element: HTMLElement, selection: Selection): void {
  const parent = element.parentNode;
  if (!parent) return;
  const children = Array.from(element.childNodes);
  for (const child of children) parent.insertBefore(child, element);
  parent.removeChild(element);
  if (children.length) selectNodes(selection, children);
}

/** Wrap the selected words in a new element. */
function wrap(range: Range, element: HTMLElement, selection: Selection): void {
  try {
    range.surroundContents(element);
  } catch {
    // A selection that starts and ends in different elements cannot be
    // surrounded in place, so its content moves into the new element.
    element.appendChild(range.extractContents());
    range.insertNode(element);
  }
  const next = document.createRange();
  next.selectNodeContents(element);
  selection.removeAllRanges();
  selection.addRange(next);
}

/**
 * Turn one inline format on or off around the selection.
 *
 * Returns false when there is nothing to format: no editable element, no
 * selection, or a caret alone with no element of that format to remove.
 */
export function toggleInlineFormat(format: InlineFormat): boolean {
  const root = editableFromSelection();
  const selection = window.getSelection();
  if (!root || !selection || selection.rangeCount === 0) return false;
  const range = selection.getRangeAt(0);
  if (!root.contains(range.commonAncestorContainer)) return false;
  const tag = TAGS[format];
  const existing = enclosing(range.commonAncestorContainer, tag, root);
  if (existing) {
    unwrap(existing, selection);
    return true;
  }
  if (range.collapsed) return false;
  wrap(range, document.createElement(tag), selection);
  return true;
}

/** The link the selection already sits in, if any. */
function enclosingLink(range: Range, root: HTMLElement): HTMLAnchorElement | null {
  return enclosing(range.commonAncestorContainer, 'a', root) as HTMLAnchorElement | null;
}

/**
 * Link the selected words, or point the link they sit in at a new address.
 *
 * Returns false when there is no selection to link.
 */
export function applyInlineLink(url: string): boolean {
  const root = editableFromSelection();
  const selection = window.getSelection();
  const address = safeInlineLinkHref(url);
  if (!root || !selection || selection.rangeCount === 0 || !address) return false;
  const range = selection.getRangeAt(0);
  if (!root.contains(range.commonAncestorContainer)) return false;
  const existing = enclosingLink(range, root);
  if (existing) {
    existing.setAttribute('href', address);
    return true;
  }
  if (range.collapsed) return false;
  const anchor = document.createElement('a');
  anchor.setAttribute('href', address);
  wrap(range, anchor, selection);
  return true;
}
