import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import SidebarContent from './SidebarContent.svelte';
import { app } from '../../app-state.svelte';
import { ownerQueueState } from '../../owner-queue-state.svelte';
import { botsState } from '../../bots-state.svelte';
import { scheduledState } from '../../scheduled-state.svelte';
import type { Conversation } from '../../api';

function conversation(): Conversation {
  return {
    id: 'chat-1',
    title: 'Movable chat',
    created_at_ms: 1,
    updated_at_ms: 2,
    archived: false,
    pinned: false,
    folder_id: null,
    generating: false
  } as unknown as Conversation;
}

beforeEach(() => {
  vi.spyOn(ownerQueueState, 'attach').mockReturnValue(() => {});
  app.conversations = [conversation()];
  app.folders = [];
  app.selectedConversationId = '';
  app.showArchived = false;
  app.sidebarOpen = false;
  app.booting = false;
  app.sidebarSections = { pinned: true, projects: true, recents: true };
  botsState.bots = [];
  scheduledState.tasks = [];
  scheduledState.unread = 0;
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  app.conversations = [];
  app.folders = [];
  app.selectedConversationId = '';
  app.sidebarOpen = false;
  botsState.bots = [];
  scheduledState.tasks = [];
  scheduledState.unread = 0;
});

describe('sidebar chrome', () => {
  it('keeps work items navigation separate from owner attention', async () => {
    const startingHash = window.location.hash;
    render(SidebarContent);

    expect(screen.getByRole('button', { name: 'Owner queue' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Pages' })).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Library' })).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: 'Work items' }));
    expect(window.location.hash).toBe('#/tasks');
    window.location.hash = startingHash;
  });

  it('places the primary band ahead of the navigation in the scrollport', () => {
    const { container } = render(SidebarContent);
    const body = container.querySelector('.sidebar-body');
    const band = container.querySelector('.sidebar-primary-band');
    const nav = container.querySelector('.sidebar-nav');

    expect(body?.firstElementChild).toBe(band);
    expect(band).not.toBeNull();
    expect(nav).not.toBeNull();
    expect(band!.contains(container.querySelector('.sidebar-primary'))).toBe(true);
    expect(band!.contains(container.querySelector('.sidebar-search'))).toBe(true);
    expect(band!.compareDocumentPosition(nav!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it('portals the row menu and submits the project form', async () => {
    const createProjectForConversation = vi.spyOn(app, 'createProjectForConversation').mockResolvedValue(true);
    render(SidebarContent);

    const trigger = screen.getByRole('button', { name: 'Actions for Movable chat' });
    trigger.focus();
    await fireEvent.keyDown(trigger, { key: 'ArrowDown', code: 'ArrowDown' });
    const menu = await waitFor(() => {
      const current = document.querySelector<HTMLElement>('.conversation-menu-content');
      if (!current) throw new Error('Conversation menu did not open');
      return current;
    });
    expect(menu.closest('.conversation-row')).toBeNull();
    const input = screen.getByRole('textbox', { name: 'New project name' }) as HTMLInputElement;
    await waitFor(() => expect(document.activeElement).toBe(input));
    await fireEvent.input(input, { target: { value: 'Created from menu' } });
    await fireEvent.submit(input.closest('form')!);

    expect(createProjectForConversation).toHaveBeenCalledWith('chat-1', 'Created from menu');
    await waitFor(() => expect(document.querySelector('.conversation-menu-content')).toBeNull());
  });

  it('restores a failed project draft without reopening the menu', async () => {
    vi.spyOn(app, 'createProjectForConversation').mockResolvedValue(false);
    render(SidebarContent);

    await fireEvent.click(screen.getByRole('button', { name: 'Actions for Movable chat' }));
    const input = await screen.findByRole('textbox', { name: 'New project name' }) as HTMLInputElement;
    await fireEvent.input(input, { target: { value: 'Retry this project' } });
    await fireEvent.submit(input.closest('form')!);
    await waitFor(() => expect(document.querySelector('.conversation-menu-content')).toBeNull());

    await fireEvent.click(screen.getByRole('button', { name: 'Actions for Movable chat' }));
    const reopenedInput = await screen.findByRole('textbox', { name: 'New project name' }) as HTMLInputElement;
    expect(reopenedInput.value).toBe('Retry this project');
  });
});
