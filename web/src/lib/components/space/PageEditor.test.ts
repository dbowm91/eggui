import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, createEvent, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import PageEditor from './PageEditor.svelte';
import type { PageDetail } from '../../space-api';

const page: PageDetail = {
  id: 'page-1', parent_id: null, title: 'Living page', body_md: 'Unsaved draft', revision: 3,
  created_at_ms: 1, updated_at_ms: 2, archived_at_ms: null, auto_apply: false, last_refresh_at_ms: null, path: [], assets: []
};

function props(overrides: Record<string, unknown> = {}) {
  return {
    page, title: page.title, body: 'Unsaved draft', saving: false, dirty: true, error: '', conflict: null,
    onTitleChange: vi.fn(), onBodyChange: vi.fn(), onSave: vi.fn(), onReload: vi.fn(), onCopyDraft: vi.fn(),
    ...overrides
  };
}

beforeEach(() => {
  window.localStorage.clear();
  vi.spyOn(window, 'confirm').mockReturnValue(true);
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe('page editor proposal notices and preview', () => {
  it('keeps proposal notices and the editor draft while rendering Markdown by section', async () => {
    const onReload = vi.fn();
    render(PageEditor, { props: props({
      body: '# First\nFirst body\n## Nested\nNested body\n# Second\nSecond body',
      pendingProposalCount: 2, appliedProposalRevision: 4, onReload
    }) });

    expect(screen.getByText('2 pending proposals need review. Your editor has not been reloaded.')).toBeTruthy();
    expect(screen.getByText('A proposal was applied as revision 4. Your open editor and draft were not reloaded.')).toBeTruthy();
    expect(screen.getByRole('heading', { name: 'First' })).toBeTruthy();
    expect(screen.getByRole('heading', { name: 'Nested' })).toBeTruthy();
    expect(screen.getByRole('heading', { name: 'Second' })).toBeTruthy();
    expect(screen.getByText('First body')).toBeTruthy();
    expect(screen.getByText('Nested body')).toBeTruthy();
    expect((screen.getByRole('textbox', { name: 'Markdown editor' }) as HTMLTextAreaElement).value).toContain('# First');
    await fireEvent.click(screen.getByRole('button', { name: 'Reload current page' }));
    expect(onReload).toHaveBeenCalledOnce();
  });
});

describe('page editor title', () => {
  it('constrains the headingless body and keeps title editing single-line', async () => {
    const onTitleChange = vi.fn();
    const { container } = render(PageEditor, { props: props({ body: 'Headingless body', onTitleChange }) });
    const bodyRoot = container.querySelector('.space-document > .page-blocks');
    expect(bodyRoot).not.toBeNull();
    expect(bodyRoot?.classList.contains('page-blocks')).toBe(true);

    const title = screen.getByRole('textbox', { name: 'Page title' }) as HTMLTextAreaElement;
    expect(title.tagName).toBe('TEXTAREA');
    expect(title.rows).toBe(1);
    expect(title.maxLength).toBe(160);
    await fireEvent.input(title, { target: { value: 'Changed title' } });
    expect(onTitleChange).toHaveBeenCalledWith('Changed title');

    const enter = createEvent.keyDown(title, { key: 'Enter' });
    fireEvent(title, enter);
    expect(enter.defaultPrevented).toBe(true);
  });

  it('normalizes pasted newlines and grows to the title scroll height', async () => {
    const onTitleChange = vi.fn();
    render(PageEditor, { props: props({ onTitleChange }) });
    const title = screen.getByRole('textbox', { name: 'Page title' }) as HTMLTextAreaElement;
    title.setSelectionRange(0, title.value.length);
    const paste = createEvent.paste(title, {
      clipboardData: { getData: () => 'Long title\ncontinues' } as unknown as DataTransfer
    });
    fireEvent(title, paste);
    expect(paste.defaultPrevented).toBe(true);
    expect(title.value).toBe('Long title continues');
    expect(onTitleChange).toHaveBeenLastCalledWith('Long title continues');

    Object.defineProperty(title, 'scrollHeight', { configurable: true, value: 72 });
    await fireEvent.input(title, { target: { value: 'A title that wraps on narrow screens' } });
    expect(title.style.height).toBe('72px');
  });
});

describe('page section folds and actions', () => {
  it('folds locally, persists by page, and does not send a body or save operation', async () => {
    const onBodyChange = vi.fn();
    const onSave = vi.fn();
    const body = '# One\nBody one\n# Two\nBody two\n';
    const firstRender = render(PageEditor, { props: props({ body, onBodyChange, onSave }) });
    const fold = screen.getByRole('button', { name: 'Fold section One' });
    expect(fold.getAttribute('aria-controls')).toContain('page-section-body-');
    expect(fold.getAttribute('aria-expanded')).toBe('true');
    await fireEvent.click(fold);
    expect(fold.getAttribute('aria-expanded')).toBe('false');
    expect(screen.getByText('Body one').closest('[hidden]')).not.toBeNull();
    expect(screen.getByRole('heading', { name: 'One' })).toBeTruthy();
    expect(onBodyChange).not.toHaveBeenCalled();
    expect(onSave).not.toHaveBeenCalled();
    expect(JSON.parse(window.localStorage.getItem('eggui.pageFolds.page-1') ?? '[]')).toHaveLength(1);
    firstRender.unmount();
    render(PageEditor, { props: props({ body }) });
    expect(screen.getByRole('button', { name: 'Unfold section One' }).getAttribute('aria-expanded')).toBe('false');
  });

  it('prunes unknown fold keys when the current body no longer has those headings', async () => {
    window.localStorage.setItem('eggui.pageFolds.page-1', JSON.stringify(['2|gone|1']));
    render(PageEditor, { props: props({ body: '# Here\nVisible' }) });
    await waitFor(() => expect(window.localStorage.getItem('eggui.pageFolds.page-1')).toBe('[]'));
  });

  it('keeps section mutations in the draft and preserves a stale-save conflict', async () => {
    const onBodyChange = vi.fn();
    const onSave = vi.fn();
    const body = '# One\none\n# Two\ntwo\n';
    render(PageEditor, { props: props({
      body, dirty: true, onBodyChange, onSave,
      conflict: { currentRevision: 4, currentBodySha256: 'current' }
    }) });
    await fireEvent.click(screen.getByRole('button', { name: 'Actions for section Two' }));
    const menu = await screen.findByRole('menu');
    expect(menu).toBeTruthy();
    await fireEvent.click(screen.getByRole('menuitem', { name: 'Move up' }));
    expect(onBodyChange).toHaveBeenCalledWith('# Two\ntwo\n# One\none\n');
    expect(onBodyChange).not.toHaveBeenCalledWith(expect.stringContaining('saved'));
    expect(screen.getByRole('alert').textContent).toContain('Your draft remains unchanged.');
    expect((screen.getByRole('button', { name: 'Save' }) as HTMLButtonElement).disabled).toBe(false);
    expect(onSave).not.toHaveBeenCalled();
  });

  it('asks once before deleting and names the selected section', async () => {
    const onBodyChange = vi.fn();
    render(PageEditor, { props: props({ body: '# Keep\na\n# Remove me\nb\n', onBodyChange }) });
    await fireEvent.click(screen.getByRole('button', { name: 'Actions for section Remove me' }));
    await fireEvent.click(await screen.findByRole('menuitem', { name: 'Delete' }));
    expect(window.confirm).toHaveBeenCalledOnce();
    expect(window.confirm).toHaveBeenCalledWith('Delete the “Remove me” section?');
    expect(onBodyChange).toHaveBeenCalledWith('# Keep\na\n');
  });

  it('restores focus to the handle on Escape and never returns the caret to the Markdown', async () => {
    const body = '# One\none\n# Two\ntwo\n';
    const onBodyChange = vi.fn();
    render(PageEditor, { props: props({ body, onBodyChange }) });
    const trigger = screen.getByRole('button', { name: 'Actions for section One' });
    await fireEvent.click(trigger);
    const menu = await screen.findByRole('menu');
    await fireEvent.keyDown(menu, { key: 'Escape' });
    await waitFor(() => expect(document.activeElement).toBe(trigger));

    await fireEvent.click(trigger);
    await fireEvent.click(await screen.findByRole('menuitem', { name: 'Insert below' }));
    const input = await screen.findByRole('textbox', { name: 'New heading' });
    await fireEvent.input(input, { target: { value: 'New part' } });
    await fireEvent.submit(input.closest('form')!);
    expect(onBodyChange).toHaveBeenCalledWith('# One\none\n# New part\n# Two\ntwo\n');
    // The mirror is storage, not a surface: the owner writes in the document.
    const editor = screen.getByRole('textbox', { name: 'Markdown editor' });
    expect(document.activeElement).not.toBe(editor);
  });

  it('restores the original block and suppresses the blur commit on Escape', async () => {
    const onBodyChange = vi.fn();
    const view = render(PageEditor, { props: props({ body: 'Original', onBodyChange }) });
    const editable = screen.getByRole('textbox', { name: 'Original' }) as HTMLElement;
    await fireEvent.focus(editable);
    editable.innerHTML = 'Edited';
    await fireEvent.input(editable);
    expect(onBodyChange).toHaveBeenLastCalledWith('Edited');
    await view.rerender(props({ body: 'Edited', onBodyChange }));

    await fireEvent.keyDown(editable, { key: 'Escape' });
    expect(onBodyChange).toHaveBeenLastCalledWith('Original');
    expect(onBodyChange).toHaveBeenCalledTimes(2);
    expect(editable.textContent).toBe('Original');
  });

  it('leaves a read-only page without content mutation controls enabled', () => {
    render(PageEditor, { props: props({ body: '# Locked\nText', disabled: true }) });
    expect((screen.getByRole('button', { name: 'Actions for section Locked' }) as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByRole('textbox', { name: 'Markdown editor' }) as HTMLTextAreaElement).disabled).toBe(true);
    expect((screen.getByRole('button', { name: 'Save' }) as HTMLButtonElement).disabled).toBe(true);
  });
});
