import { afterEach, describe, expect, it } from 'vitest';
import { applyInlineLink, toggleInlineFormat } from './inline-format';

function editor(html: string): HTMLElement {
  const root = document.createElement('div');
  root.setAttribute('contenteditable', 'true');
  root.innerHTML = html;
  document.body.append(root);
  return root;
}

/** Select the first run of the given text inside the editor. */
function select(root: HTMLElement, text: string): Range {
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  while (walker.nextNode()) {
    const node = walker.currentNode as Text;
    const at = node.data.indexOf(text);
    if (at < 0) continue;
    const range = document.createRange();
    range.setStart(node, at);
    range.setEnd(node, at + text.length);
    const selection = window.getSelection();
    selection?.removeAllRanges();
    selection?.addRange(range);
    return range;
  }
  throw new Error('text not found: ' + text);
}

function caret(root: HTMLElement, text: string): void {
  const range = select(root, text);
  range.collapse(true);
  window.getSelection()?.removeAllRanges();
  window.getSelection()?.addRange(range);
}

afterEach(() => {
  window.getSelection()?.removeAllRanges();
  document.body.innerHTML = '';
});

describe('toggleInlineFormat', () => {
  it('wraps the selected words in strong and takes it off on a second press', () => {
    const root = editor('the owner writes');

    select(root, 'owner');
    expect(toggleInlineFormat('bold')).toBe(true);
    expect(root.innerHTML).toBe('the <strong>owner</strong> writes');

    expect(toggleInlineFormat('bold')).toBe(true);
    expect(root.innerHTML).toBe('the owner writes');
  });

  it('wraps the selected words in em and code', () => {
    const root = editor('the owner writes');

    select(root, 'owner');
    expect(toggleInlineFormat('italic')).toBe(true);
    expect(root.innerHTML).toBe('the <em>owner</em> writes');

    select(root, 'writes');
    expect(toggleInlineFormat('code')).toBe(true);
    expect(root.innerHTML).toBe('the <em>owner</em> <code>writes</code>');
  });

  it('leaves a caret alone rather than starting an empty format', () => {
    const root = editor('the owner writes');
    caret(root, 'owner');

    expect(toggleInlineFormat('bold')).toBe(false);
    expect(root.innerHTML).toBe('the owner writes');
  });

  it('refuses a selection outside an editable element', () => {
    const plain = document.createElement('p');
    plain.textContent = 'the owner writes';
    document.body.append(plain);
    select(plain, 'owner');

    expect(toggleInlineFormat('bold')).toBe(false);
    expect(plain.innerHTML).toBe('the owner writes');
  });

  it('keeps the selection on the same words, so a second press applies to them', () => {
    const root = editor('the owner writes');

    select(root, 'owner');
    expect(toggleInlineFormat('bold')).toBe(true);
    const selection = window.getSelection();
    expect(selection?.toString()).toBe('owner');
  });
});

describe('applyInlineLink', () => {
  it('links the selected words and re-points the link it sits in', () => {
    const root = editor('the owner writes');

    select(root, 'owner');
    expect(applyInlineLink(' https://example.test/owner ')).toBe(true);
    expect(root.innerHTML).toBe('the <a href="https://example.test/owner">owner</a> writes');

    expect(applyInlineLink('https://example.test/other')).toBe(true);
    expect(root.innerHTML).toBe('the <a href="https://example.test/other">owner</a> writes');
  });

  it('accepts only http(s) and relative targets and leaves unsafe schemes unwrapped', () => {
    const root = editor('the owner writes');

    select(root, 'owner');
    expect(applyInlineLink('javascript:alert(1)')).toBe(false);
    expect(applyInlineLink('data:text/html,hi')).toBe(false);
    expect(root.innerHTML).toBe('the owner writes');

    expect(applyInlineLink('/docs/owner')).toBe(true);
    expect(root.innerHTML).toBe('the <a href="/docs/owner">owner</a> writes');
  });

  it('refuses an empty address and a caret', () => {
    const root = editor('the owner writes');

    select(root, 'owner');
    expect(applyInlineLink('   ')).toBe(false);
    caret(root, 'owner');
    expect(applyInlineLink('https://example.test/owner')).toBe(false);
    expect(root.innerHTML).toBe('the owner writes');
  });
});
