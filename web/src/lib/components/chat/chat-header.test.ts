import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import ChatWorkspace from './ChatWorkspace.svelte';
import { app } from '../../app-state.svelte';
import type { ConversationDetail } from '../../api';

function detail(branchNames: string[]): ConversationDetail {
  return {
    conversation: {
      id: 'conversation-header',
      title: 'Header fixture',
      created_at_ms: 1,
      updated_at_ms: 1,
      selected_branch_id: 'branch-1',
      archived: false,
      pinned: false,
      folder_id: null,
      folder_name: null,
      instructions: null,
      memory_enabled: true,
      model_plugins: true,
      model_ui: true,
      model_web_search: true
    },
    messages: [],
    branches: branchNames.map((name, index) => ({
      id: 'branch-' + (index + 1),
      conversation_id: 'conversation-header',
      name,
      tip_message_id: null,
      created_at_ms: index + 1
    }))
  };
}

beforeEach(() => {
  app.selectedConversationId = 'conversation-header';
  app.conversationDetail = detail(['Main']);
  app.conversations = [];
  app.contextPanel = null;
  app.connections = [];
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  app.selectedConversationId = '';
  app.conversationDetail = null;
  app.conversations = [];
  app.contextPanel = null;
  app.connections = [];
});

describe('chat header', () => {
  it('removes the repeated subtitle and omits a version group for one branch', async () => {
    const { container } = render(ChatWorkspace);
    expect(container.querySelector('.chat-subtitle')).toBeNull();

    await fireEvent.click(screen.getByRole('button', { name: 'Conversation actions' }));
    await screen.findByRole('menu');
    expect(screen.queryByText('Version', { exact: true })).toBeNull();
  });

  it('shows one checked item per branch and activates the chosen version', async () => {
    app.conversationDetail = detail(['Main', 'Edit 1', 'Edit 2']);
    const activateBranch = vi.spyOn(app, 'activateBranch').mockResolvedValue();
    render(ChatWorkspace);

    await fireEvent.click(screen.getByRole('button', { name: 'Conversation actions' }));
    await screen.findByRole('menu');
    const items = await screen.findAllByRole('menuitemradio');
    expect(items).toHaveLength(3);
    expect(items.filter(item => item.getAttribute('aria-checked') === 'true')).toHaveLength(1);
    expect(items[0].getAttribute('aria-checked')).toBe('true');

    await fireEvent.click(screen.getByRole('menuitemradio', { name: 'Edit 1' }));
    expect(activateBranch).toHaveBeenCalledWith('branch-2');
  });
});
