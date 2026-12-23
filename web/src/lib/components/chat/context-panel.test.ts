import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, within } from '@testing-library/svelte';

vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return {
    ...actual,
    botContextPreview: vi.fn()
  };
});

import ContextPanel from './ContextPanel.svelte';
import ChatWorkspace from './ChatWorkspace.svelte';
import * as api from '../../api';
import { app } from '../../app-state.svelte';
import { memoryModeExplanations } from '../../memory';
import { botsState } from '../../bots-state.svelte';
import type { BotContextPreview, BotRecord, ConversationContext, ConversationDetail } from '../../api';

function bot(overrides: Partial<BotRecord> = {}): BotRecord {
  return {
    id: 'b1',
    name: 'Ada',
    icon: 'sparkles',
    color: 'slate',
    conversation_id: 'conv-b1',
    folder_id: 'folder-b1',
    owner_context_enabled: true,
    instructions: null,
    onboarding: 'complete',
    state: 'active',
    pause_reason: null,
    created_at_ms: 1,
    updated_at_ms: 1,
    retired_at_ms: null,
    unread_count: 0,
    last_activity_at_ms: null,
    ...overrides
  };
}

function preview(overrides: Partial<BotContextPreview> = {}): BotContextPreview {
  return {
    bot_id: 'b1',
    context_profile: 'chat',
    total_bytes: 20_480,
    budget_bytes: 98_304,
    sections: [
      {
        section: 'summary',
        bytes: 2_048,
        cap_bytes: 8_192,
        truncated: false,
        detail: 'Installed summary v3, through message msg-0123.'
      },
      {
        section: 'tail',
        bytes: 8_192,
        cap_bytes: 65_536,
        truncated: true,
        detail: 'Recent tail was cut at 80 messages.'
      },
      {
        section: 'continuity',
        bytes: 1_024,
        cap_bytes: 8_192,
        truncated: false,
        detail: 'Continuity note v2.'
      },
      {
        section: 'bot_memory',
        bytes: 2_560,
        cap_bytes: 10_240,
        truncated: false,
        detail: '1 bot item included.'
      },
      {
        section: 'owner_context',
        bytes: 512,
        cap_bytes: 2_048,
        truncated: false,
        detail: '1 owner item included.'
      }
    ],
    summary_version: 3,
    continuity_version: 2,
    memory_items: [
      { id: 'm1', title: 'Prefers concise answers', kind: 'preference', channel: 'bot' },
      { id: 'm2', title: 'Owner timezone is Pacific', kind: 'fact', channel: 'owner' }
    ],
    tail_messages: 80,
    ...overrides
  };
}

function detail(): ConversationDetail {
  return {
    conversation: {
      id: 'conv-b1',
      title: 'Ada',
      created_at_ms: 1,
      updated_at_ms: 1,
      selected_branch_id: 'branch-1',
      archived: false,
      pinned: false,
      folder_id: 'folder-b1',
      folder_name: 'Ada',
      page_id: null,
      instructions: null,
      memory_enabled: true,
      model_plugins: true,
      model_ui: true,
      model_web_search: true
    },
    messages: [],
    branches: [
      {
        id: 'branch-1',
        conversation_id: 'conv-b1',
        name: 'Main',
        tip_message_id: null,
        created_at_ms: 1
      }
    ]
  };
}

function openBotConversation() {
  botsState.bots = [bot()];
  app.selectedConversationId = 'conv-b1';
  app.conversationDetail = detail();
  app.contextPanel = 'bot-context';
}

beforeEach(() => {
  vi.mocked(api.botContextPreview).mockResolvedValue(preview());
  botsState.bots = [];
  botsState.contextPreviewByBot = {};
  botsState.contextPreviewLoading = {};
  botsState.contextPreviewError = {};
  app.connections = [];
  app.folders = [];
  app.memoryEnabled = true;
  app.contextPanel = null;
  app.selectedConversationId = '';
  app.conversationDetail = null;
  app.effectiveContext = null;
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  botsState.bots = [];
  botsState.contextPreviewByBot = {};
  botsState.contextPreviewLoading = {};
  botsState.contextPreviewError = {};
  app.connections = [];
  app.folders = [];
  app.memoryEnabled = true;
  app.contextPanel = null;
  app.selectedConversationId = '';
  app.conversationDetail = null;
  app.effectiveContext = null;
});

describe('Bot context panel', () => {
  it('switches to the wake profile, which carries the outcomes section', async () => {
    const wakePreview = preview({
      context_profile: 'wake',
      budget_bytes: 69_632,
      sections: [
        {
          section: 'summary',
          bytes: 2_048,
          cap_bytes: 8_192,
          truncated: false,
          detail: 'Installed summary v3.'
        },
        {
          section: 'continuity',
          bytes: 1_024,
          cap_bytes: 8_192,
          truncated: false,
          detail: 'Continuity note v2.'
        },
        {
          section: 'outcomes',
          bytes: 512,
          cap_bytes: 2_048,
          truncated: false,
          detail: '2 terminal wakes after the continuity note, up to 8 / 2 KiB.'
        },
        {
          section: 'tail',
          bytes: 8_192,
          cap_bytes: 40_960,
          truncated: false,
          detail: '40 messages after the summary watermark.'
        },
        {
          section: 'bot_memory',
          bytes: 2_560,
          cap_bytes: 10_240,
          truncated: false,
          detail: '1 bot item included.'
        },
        {
          section: 'owner_context',
          bytes: 512,
          cap_bytes: 2_048,
          truncated: false,
          detail: '1 owner item included.'
        }
      ]
    });
    vi.mocked(api.botContextPreview).mockResolvedValue(wakePreview);
    openBotConversation();
    render(ContextPanel);

    const panel = screen.getByRole('tabpanel', { name: 'Bot context' });
    await within(panel).findByText('Recent tail');
    const wake = panel.querySelector('[data-context-profile="wake"]') as HTMLButtonElement;
    await fireEvent.click(wake);

    await vi.waitFor(() =>
      expect(api.botContextPreview).toHaveBeenCalledWith('b1', 'branch-1', {
        profile: 'wake',
        reason: ''
      })
    );
    const outcomes = await vi.waitFor(() => {
      const section = panel.querySelector('[data-context-section="outcomes"]') as HTMLElement;
      expect(section).toBeTruthy();
      return section;
    });
    expect(within(outcomes).getByText('Recent outcomes')).toBeTruthy();
    expect(within(outcomes).getByText('512 B of 2 KiB')).toBeTruthy();
    expect(within(outcomes).getByText(/2 terminal wakes/)).toBeTruthy();
    // The order is the composition order, not the arrival order.
    expect(
      Array.from(panel.querySelectorAll('[data-context-section]')).map(section =>
        section.getAttribute('data-context-section')
      )
    ).toEqual(['summary', 'continuity', 'outcomes', 'tail', 'bot_memory', 'owner_context']);
  });

  it('renders every section with its bytes against its cap, the truncation marker and the versions', async () => {
    openBotConversation();
    render(ContextPanel);

    const panel = screen.getByRole('tabpanel', { name: 'Bot context' });
    expect(panel.textContent).toContain(
      'This is the context the bot is given for its next turn'
    );
    expect(panel.textContent).toContain('not a message in this');
    expect(panel.textContent).toContain('conversation');

    await within(panel).findByText('Recent tail');
    expect(api.botContextPreview).toHaveBeenCalledWith('b1', 'branch-1', {
      profile: 'chat',
      reason: ''
    });

    const summary = panel.querySelector('[data-context-section="summary"]') as HTMLElement;
    expect(within(summary).getByText('Summary')).toBeTruthy();
    expect(within(summary).getByText('2 KiB of 8 KiB')).toBeTruthy();
    expect(within(summary).getByText('Installed summary v3, through message msg-0123.')).toBeTruthy();
    expect(summary.querySelector('[data-context-truncated]')).toBeNull();

    const tail = panel.querySelector('[data-context-section="tail"]') as HTMLElement;
    expect(within(tail).getByText('8 KiB of 64 KiB')).toBeTruthy();
    expect(within(tail).getByText('Truncated')).toBeTruthy();
    expect(within(tail).getByText('Recent tail was cut at 80 messages.')).toBeTruthy();

    // Total against the budget, plus the summary/continuity versions and tail count.
    expect(within(panel).getByText('20 KiB of 96 KiB')).toBeTruthy();
    expect(within(panel).getByText('v3')).toBeTruthy();
    expect(within(panel).getByText('v2')).toBeTruthy();
    expect(within(panel).getByText('80')).toBeTruthy();
    expect(within(panel).getByText('Prefers concise answers')).toBeTruthy();
    expect(within(panel).getByText('Owner timezone is Pacific')).toBeTruthy();
    expect(within(panel).getByText('preference')).toBeTruthy();
    expect(within(panel).getAllByText('Bot memory').length).toBeGreaterThan(0);
    expect(within(panel).getAllByText('Owner context').length).toBeGreaterThan(1);
  });

  it('shows the bounded Procedures section in the context inspector', async () => {
    vi.mocked(api.botContextPreview).mockResolvedValue(preview({
      sections: [{
        section: 'procedures',
        bytes: 512,
        cap_bytes: 2_048,
        truncated: false,
        detail: '1 active playbook included.'
      }]
    }));
    openBotConversation();
    render(ContextPanel);

    const panel = screen.getByRole('tabpanel', { name: 'Bot context' });
    const procedures = await vi.waitFor(() => {
      const section = panel.querySelector('[data-context-section="procedures"]') as HTMLElement;
      expect(section).toBeTruthy();
      return section;
    });
    expect(within(procedures).getByRole('heading', { name: 'Procedures' })).toBeTruthy();
    expect(within(procedures).getByText('512 B of 2 KiB')).toBeTruthy();
    expect(within(procedures).getByText('1 active playbook included.')).toBeTruthy();
  });

  it('states an empty memory section without inventing items', async () => {
    vi.mocked(api.botContextPreview).mockResolvedValue(preview({ memory_items: [] }));
    openBotConversation();
    render(ContextPanel);

    expect(
      await screen.findByText('No memory items are included in this context.')
    ).toBeTruthy();
  });

  it('shows a failed preview as an error without blocking the conversation', async () => {
    vi.mocked(api.botContextPreview).mockRejectedValue(
      new Error('The composed context could not be assembled.')
    );
    openBotConversation();
    render(ContextPanel);

    expect(await screen.findByRole('alert')).toHaveProperty(
      'textContent',
      'The composed context could not be assembled.'
    );
    expect(screen.getByText('A failed preview never blocks sending a message.')).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Try again' })).toBeTruthy();

    vi.mocked(api.botContextPreview).mockResolvedValue(preview());
    await fireEvent.click(screen.getByRole('button', { name: 'Try again' }));

    expect(await screen.findByText('Recent tail')).toBeTruthy();
    expect(within(screen.getByRole('tabpanel', { name: 'Bot context' })).queryByRole('alert')).toBeNull();
  });

  it('does not present a bot context for an ordinary conversation', async () => {
    botsState.bots = [bot()];
    app.selectedConversationId = 'conv-ordinary';
    app.conversationDetail = { ...detail(), conversation: { ...detail().conversation, id: 'conv-ordinary', title: 'Notes' } };
    app.contextPanel = 'bot-context';
    render(ContextPanel);

    expect(screen.getByText('This conversation is not a bot chat.')).toBeTruthy();
    expect(api.botContextPreview).not.toHaveBeenCalled();
  });

  it('shows the bound model read-only in Details for a bot chat', () => {
    app.connections = [
      {
        id: 'conn-1',
        name: 'Local models',
        base_url: 'http://127.0.0.1:11434/v1',
        models_url: null,
        authentication_configured: false,
        send_opencode_session: false
      }
    ];
    botsState.bots = [bot({ model_connection_id: 'conn-1', model_id: 'llama3.1' })];
    app.selectedConversationId = 'conv-b1';
    app.conversationDetail = detail();
    app.contextPanel = 'details';
    render(ContextPanel);

    const binding = document.querySelector('[data-bot-binding]') as HTMLElement;
    expect(within(binding).getByText('Local models')).toBeTruthy();
    expect(within(binding).getByText('llama3.1')).toBeTruthy();
    expect(binding.textContent).toContain('Read-only here.');
  });

  it('names every contract section, so a section never renders an empty heading', async () => {
    // The label map is a total Record over the contract section
    // names. A section the server can render but the contract does not name
    // used to render an empty heading in this panel.
    vi.mocked(api.botContextPreview).mockResolvedValue(
      preview({
        sections: [
          { section: 'team', bytes: 10, cap_bytes: 100, truncated: false, detail: '1 agent rows' },
          { section: 'episodes', bytes: 10, cap_bytes: 100, truncated: false, detail: '2 hot/warm episodes' },
          {
            section: 'harness_development',
            bytes: 10,
            cap_bytes: 100,
            truncated: false,
            detail: '3 recent decisions; reference data only'
          }
        ]
      })
    );
    openBotConversation();
    render(ContextPanel);

    const panel = screen.getByRole('tabpanel', { name: 'Bot context' });
    await vi.waitFor(() =>
      expect(panel.querySelector('[data-context-section="team"]')).toBeTruthy()
    );
    const headings = Array.from(panel.querySelectorAll('[data-context-section] h3')).map(node =>
      (node.textContent ?? '').trim()
    );
    expect(headings.length).toBe(3);
    expect(headings.every(heading => heading.length > 0)).toBe(true);
    expect(headings).toEqual(['Team', 'Recent episodes', 'Harness development']);
  });

  it('states the empty binding in Details without exposing a credential', () => {
    botsState.bots = [bot()];
    app.selectedConversationId = 'conv-b1';
    app.conversationDetail = detail();
    app.contextPanel = 'details';
    render(ContextPanel);

    const binding = document.querySelector('[data-bot-binding]') as HTMLElement;
    expect(binding.textContent).toContain(
      'No model bound yet — send the bot a message or choose one here.'
    );
    expect(binding.textContent).not.toMatch(/api[_-]?key|secret|token/i);
  });
});

describe('Effective conversation context panel', () => {
  it('shows one project memory mode and one inheritance explanation', () => {
    app.selectedConversationId = 'conv-b1';
    app.conversationDetail = detail();
    app.folders = [{
      id: 'folder-b1', name: 'Ada', icon: 'sparkles', color: 'slate', memory_mode: 'inherit_global'
    } as never];
    app.contextPanel = 'details';
    const { container } = render(ContextPanel);

    const projectMemory = Array.from(container.querySelectorAll('.context-memory-policy'))
      .find(node => node.querySelector('h3')?.textContent?.trim() === 'Project memory') as HTMLElement;
    expect(projectMemory).toBeTruthy();
    expect(within(projectMemory).getAllByText('Mode', { exact: true })).toHaveLength(1);
    expect(within(projectMemory).queryByText('Inheritance', { exact: true })).toBeNull();
    expect(within(projectMemory).getAllByText(memoryModeExplanations.inherit_global, { exact: true }))
      .toHaveLength(1);
  });

  it('uses server bytes and shows the summary, archive, background, and dream diagnostics', async () => {
    const measured: ConversationContext = {
      conversation_id: 'conv-b1', branch_id: 'branch-1', measure: 'assembled', source: 'last_run',
      bytes: 43_008, cap_bytes: 98_304, max_message_bytes: 256 * 1024, live_messages: 2, archived_messages: 12,
      background_branch_id: 'dream-branch', background_messages: 4,
      summary_version: 3, summary_through_message_id: 'msg-12',
      dream: { consecutive_failures: 2, paused: true, paused_until_ms: 123, notice_at_ms: null }
    };
    app.selectedConversationId = 'conv-b1';
    const storedContent = JSON.stringify([{ type: 'text', text: 'x'.repeat(100_000) }]);
    app.conversationDetail = {
      ...detail(),
      messages: [{ id: 'stored', conversation_id: 'conv-b1', branch_id: 'branch-1', parent_id: null, role: 'user', content_json: storedContent, created_at_ms: 1 }]
    };
    app.contextPanel = 'details';
    botsState.bots = [bot()];
    vi.spyOn(app, 'loadMcpConsent').mockResolvedValue();
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify(measured)));
    vi.stubGlobal('fetch', fetchMock);

    await app.loadEffectiveContext('conv-b1', 'branch-1');
    expect(app.contextBytes).toBe(43_008);
    expect(app.contextBytes).toBeLessThan(new TextEncoder().encode(storedContent).length);
    expect(app.contextLimitBytes).toBe(98_304);

    const { container } = render(ContextPanel);
    expect(container.textContent).toContain('assembled · 11k / 25k tokens');
    const effectiveRow = container.querySelector('.context-effective-row') as HTMLElement;
    expect(effectiveRow).not.toBeNull();
    expect(effectiveRow.querySelector('dt')?.textContent).toBe('Effective context');
    expect(effectiveRow.querySelector('dd')?.textContent?.replace(/\s+/g, ' ').trim())
      .toBe('assembled · 11k / 25k tokens');
    expect(container.textContent).toContain('Summary v3 · through msg-12');
    expect(container.textContent).toContain('12 earlier turns summarized');
    expect(container.textContent).toContain('4 background messages');
    expect(container.textContent).toContain('2 consecutive failures · paused');
  });

  it('shows no effective measure for an unavailable source', () => {
    app.selectedConversationId = 'conv-b1';
    app.conversationDetail = detail();
    app.contextPanel = 'details';
    app.effectiveContext = {
      conversation_id: 'conv-b1', branch_id: 'branch-1', measure: 'assembled', source: 'unavailable',
      bytes: 0, cap_bytes: 98_304, max_message_bytes: 256 * 1024, live_messages: 0, archived_messages: 0,
      background_branch_id: null, background_messages: 0, summary_version: null,
      summary_through_message_id: null, dream: null
    };
    const { container } = render(ContextPanel);

    expect(app.contextKnown).toBe(false);
    expect(container.textContent).not.toContain('Effective context');
    expect(container.textContent).not.toContain('0 B / 96 KiB');
    expect(container.textContent).not.toContain('tokens');
  });
});

describe('Chat header context toggle', () => {
  it('offers the Context toggle only for a bot conversation and opens the panel', async () => {
    botsState.bots = [bot()];
    app.selectedConversationId = 'conv-b1';
    app.conversationDetail = detail();
    app.contextPanel = null;
    render(ChatWorkspace);

    const toggle = screen.getByRole('button', { name: 'Bot context' });
    await fireEvent.click(toggle);
    expect(app.contextPanel).toBe('bot-context');
    expect(await screen.findByRole('tabpanel', { name: 'Bot context' })).toBeTruthy();
  });

  it('keeps the Context toggle out of an ordinary chat', () => {
    botsState.bots = [bot()];
    app.selectedConversationId = 'conv-ordinary';
    app.conversationDetail = {
      ...detail(),
      conversation: { ...detail().conversation, id: 'conv-ordinary', title: 'Notes' }
    };
    app.contextPanel = null;
    render(ChatWorkspace);

    expect(screen.queryByRole('button', { name: 'Bot context' })).toBeNull();
    expect(screen.getByRole('button', { name: 'Details' })).toBeTruthy();
  });
});
