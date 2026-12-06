import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';

vi.mock('../../space-api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../space-api')>();
  return { ...actual, getPage: vi.fn() };
});
import ChatWorkspace from './ChatWorkspace.svelte';
import { app } from '../../app-state.svelte';
import type { ConversationDetail } from '../../api';
import * as spaceApi from '../../space-api';
import type { PageDetail } from '../../space-api';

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
      page_id: null,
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

function detailWithPage(): ConversationDetail {
  const value = detail(['Main']);
  value.conversation = {
    ...value.conversation, page_id: 'page-1'
  } as ConversationDetail['conversation'] & { page_id: string | null };
  return value;
}

const pageDetail: PageDetail = {
  id: 'page-1', parent_id: null, title: 'Page linked from chat', body_md: '', revision: 4,
  created_at_ms: 1, updated_at_ms: 2, archived_at_ms: null,
  auto_apply: false, last_refresh_at_ms: null, path: [], assets: []
};

beforeEach(() => {
  app.selectedConversationId = 'conversation-header';
  app.conversationDetail = detail(['Main']);
  app.conversations = [];
  app.contextPanel = null;
  app.connections = [];
  vi.mocked(spaceApi.getPage).mockReset();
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

  it('shows a cached page title and current revision chip when the conversation belongs to a page', async () => {
    app.conversationDetail = detailWithPage();
    vi.mocked(spaceApi.getPage).mockResolvedValue(pageDetail);
    render(ChatWorkspace);

    const chip = await screen.findByRole('link', { name: 'Page Page linked from chat, revision 4' });
    expect(spaceApi.getPage).toHaveBeenCalledWith('page-1');
    expect(chip.getAttribute('href')).toBe('#/space/pages/page-1?chat=conversation-header');
  });

  it('shows a deleted-page notice without breaking the conversation header', async () => {
    app.conversationDetail = detailWithPage();
    vi.mocked(spaceApi.getPage).mockRejectedValue(new spaceApi.SpaceApiError(404, 'page_not_found', 'Page not found.'));
    render(ChatWorkspace);

    expect(await screen.findByText('Page deleted')).toBeTruthy();
    expect(screen.getByRole('heading', { name: 'Header fixture' })).toBeTruthy();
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
