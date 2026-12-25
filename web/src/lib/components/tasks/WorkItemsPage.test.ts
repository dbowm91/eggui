import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, screen, waitFor, render } from '@testing-library/svelte';

vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return { ...actual, agentTree: vi.fn(), waiveTaskItem: vi.fn() };
});
vi.mock('../../work-items', async importOriginal => {
  const actual = await importOriginal<typeof import('../../work-items')>();
  return { ...actual, cancelWorkItem: vi.fn(), listOwnerWorkItems: vi.fn(), verifyWorkItem: vi.fn() };
});

import * as api from '../../api';
import { listOwnerWorkItems, type OwnerWorkItemRow } from '../../work-items';
import WorkItemsPage from './WorkItemsPage.svelte';

function workItem(index: number): OwnerWorkItemRow {
  return {
    id: 'item-' + index,
    title: 'Work item ' + index,
    goal_summary: 'Goal ' + index,
    group_id: 'group-1',
    group_name: 'Release group',
    group_lead_agent_id: 'lead-1',
    group_lead_agent_name: 'Release lead',
    state: 'queued',
    assignee_agent_id: null,
    assignee_name: null,
    budget_tokens: 1000,
    budget_spent_tokens: 0,
    budget_remaining_tokens: 1000,
    deadline_ms: null,
    verification: 'unverified',
    updated_at_ms: index,
    result_summary: null,
    result_claim_count: 0,
    result_artifact_count: 0,
    result_evidence_count: 0,
    artifact_library_asset_id: null,
    artifact_attachment_id: null,
    artifact_coding_artifact_id: null,
    open_question_count: 0,
    result_projection: null
  } as OwnerWorkItemRow;
}

beforeEach(() => {
  vi.mocked(api.agentTree).mockReset().mockResolvedValue([]);
  vi.mocked(api.waiveTaskItem).mockReset();
  vi.mocked(listOwnerWorkItems).mockReset().mockResolvedValue({
    items: Array.from({ length: 25 }, (_, index) => workItem(index + 1)),
    next_cursor: null
  });
});
afterEach(() => cleanup());

describe('WorkItemsPage listbox', () => {
  it('keeps keyboard active descendants mounted across virtualized scrolling', async () => {
    render(WorkItemsPage);
    const listbox = await screen.findByRole('listbox', { name: 'Work items' });
    await waitFor(() => expect(listbox.getAttribute('aria-activedescendant')).toBe('work-item-option-item-1'));

    await fireEvent.keyDown(listbox, { key: 'ArrowDown' });
    expect(listbox.getAttribute('aria-activedescendant')).toBe('work-item-option-item-2');
    expect(document.getElementById('work-item-option-item-2')?.getAttribute('aria-selected')).toBe('true');

    await fireEvent.scroll(listbox, { target: { scrollTop: 1000 } });
    expect(listbox.hasAttribute('aria-activedescendant')).toBe(false);
    expect(document.getElementById('work-item-option-item-2')).toBeNull();

    await fireEvent.keyDown(listbox, { key: 'ArrowDown' });
    expect(listbox.getAttribute('aria-activedescendant')).toBe('work-item-option-item-3');
    expect(document.getElementById('work-item-option-item-3')?.getAttribute('aria-selected')).toBe('true');

    await fireEvent.keyDown(listbox, { key: 'End' });
    expect(listbox.getAttribute('aria-activedescendant')).toBe('work-item-option-item-25');
    expect(document.getElementById('work-item-option-item-25')?.getAttribute('aria-posinset')).toBe('25');
    await fireEvent.keyDown(listbox, { key: 'Home' });
    expect(listbox.getAttribute('aria-activedescendant')).toBe('work-item-option-item-1');
    expect(document.getElementById('work-item-option-item-1')?.getAttribute('aria-selected')).toBe('true');
  });

  it('opens the work item named by an owner-queue deep link', async () => {
    const first = workItem(1);
    const second = { ...workItem(2), state: 'review' };
    vi.mocked(listOwnerWorkItems).mockResolvedValue({ items: [first, second], next_cursor: null });

    render(WorkItemsPage, { props: { groupId: 'group-1', state: 'review', itemId: 'item-2' } });

    const listbox = await screen.findByRole('listbox', { name: 'Work items' });
    await waitFor(() => expect(listbox.getAttribute('aria-activedescendant')).toBe('work-item-option-item-2'));
    expect(listOwnerWorkItems).toHaveBeenCalledWith(
      expect.objectContaining({ group: 'group-1', state: 'review' }),
      expect.any(AbortSignal)
    );
    expect(screen.getByRole('heading', { name: 'Work item 2' })).toBeTruthy();
  });

  it('loads a new deep link once when its route props change while mounted', async () => {
    const first = workItem(1);
    const second = { ...workItem(2), state: 'review' };
    vi.mocked(listOwnerWorkItems).mockResolvedValue({ items: [first, second], next_cursor: null });

    const view = render(WorkItemsPage);
    await screen.findByRole('listbox', { name: 'Work items' });
    await waitFor(() => expect(listOwnerWorkItems).toHaveBeenCalledTimes(1));

    await view.rerender({ groupId: 'group-1', state: 'review', itemId: 'item-2' });
    await waitFor(() => expect(screen.getByRole('heading', { name: 'Work item 2' })).toBeTruthy());
    await new Promise(resolve => setTimeout(resolve, 50));

    expect(listOwnerWorkItems).toHaveBeenCalledTimes(2);
    expect(listOwnerWorkItems).toHaveBeenLastCalledWith(
      expect.objectContaining({ group: 'group-1', state: 'review' }),
      expect.any(AbortSignal)
    );
  });

  it('pages past the old four-page cap to reveal a deep-linked work item', async () => {
    vi.mocked(listOwnerWorkItems).mockImplementation(async query => {
      const cursor = query?.cursor;
      const page = cursor ? Number(cursor.slice(1)) : 1;
      const start = (page - 1) * 25 + 1;
      return {
        items: Array.from({ length: 25 }, (_, index) => workItem(start + index)),
        next_cursor: page < 6 ? 'p' + (page + 1) : null
      };
    });

    render(WorkItemsPage, { props: { itemId: 'item-130' } });

    const listbox = await screen.findByRole('listbox', { name: 'Work items' });
    await waitFor(() => expect(listbox.getAttribute('aria-activedescendant')).toBe('work-item-option-item-130'));
    expect(screen.getByRole('heading', { name: 'Work item 130' })).toBeTruthy();
    expect(listOwnerWorkItems).toHaveBeenCalledTimes(6);
  });

  it('shows a notice when a deep-linked work item is absent from the exhausted list', async () => {
    vi.mocked(listOwnerWorkItems).mockImplementation(async query => {
      const cursor = query?.cursor;
      const page = cursor ? Number(cursor.slice(1)) : 1;
      const start = (page - 1) * 25 + 1;
      return {
        items: Array.from({ length: 25 }, (_, index) => workItem(start + index)),
        next_cursor: page < 2 ? 'p2' : null
      };
    });

    render(WorkItemsPage, { props: { itemId: 'item-999' } });

    await screen.findByRole('listbox', { name: 'Work items' });
    await waitFor(() => expect(screen.getByText('The linked work item was not found in the current list.')).toBeTruthy());
    expect(listOwnerWorkItems).toHaveBeenCalledTimes(2);
    expect(screen.getByRole('heading', { name: 'Work item 1' })).toBeTruthy();
  });
});
