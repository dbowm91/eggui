import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import PageEditor from './PageEditor.svelte';
import type { PageDetail } from '../../space-api';

afterEach(cleanup);

const page: PageDetail = {
  id: 'page-1', parent_id: null, title: 'Living page', body_md: 'Unsaved draft', revision: 3,
  created_at_ms: 1, updated_at_ms: 2, archived_at_ms: null, auto_apply: false, last_refresh_at_ms: null, path: [], assets: []
};

describe('page editor proposal notices', () => {
  it('shows pending and applied proposal notices without replacing the editor draft', async () => {
    const onReload = vi.fn();
    render(PageEditor, { props: {
      page, title: page.title, body: 'Unsaved draft', saving: false, dirty: true, error: '', conflict: null,
      pendingProposalCount: 2, appliedProposalRevision: 4, onTitleChange: vi.fn(), onBodyChange: vi.fn(),
      onSave: vi.fn(), onReload, onCopyDraft: vi.fn()
    } });

    expect(screen.getByText('2 pending refresh proposals need review. Your editor has not been reloaded.')).toBeTruthy();
    expect(screen.getByText('A proposal was applied as revision 4. Your open editor and draft were not reloaded.')).toBeTruthy();
    expect((screen.getByRole('textbox', { name: 'Markdown editor' }) as HTMLTextAreaElement).value).toBe('Unsaved draft');
    await fireEvent.click(screen.getByRole('button', { name: 'Reload current page' }));
    expect(onReload).toHaveBeenCalledOnce();
  });
});
