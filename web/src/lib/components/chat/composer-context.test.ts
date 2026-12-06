import { tick } from 'svelte';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { cleanup, render } from '@testing-library/svelte';
import Composer from './Composer.svelte';
import { app } from '../../app-state.svelte';
import type { ConversationContext, ConversationDetail } from '../../api';

const conversation: ConversationDetail['conversation'] = {
  id: 'c1', title: 'Composer chat', created_at_ms: 1, updated_at_ms: 1,
  selected_branch_id: 'b1', archived: false, pinned: false, folder_id: null,
  folder_name: null, page_id: null, instructions: null, memory_enabled: true,
  model_plugins: true, model_ui: true, model_web_search: true
};

function context(source: ConversationContext['source']): ConversationContext {
  return {
    conversation_id: 'c1', branch_id: 'b1', measure: 'composed', source,
    bytes: source === 'last_run' ? 110_000 : 0, cap_bytes: 96 * 1024,
    max_message_bytes: 256 * 1024,
    live_messages: 1, archived_messages: 0, background_branch_id: null,
    background_messages: 0, dream: null, summary_version: null,
    summary_through_message_id: null
  };
}

beforeEach(() => {
  app.online = true;
  app.selectedConversationId = 'c1';
  app.selectedConnectionId = 'connection';
  app.selectedModelId = 'model';
  app.messageDraft = 'Send this';
  app.pendingAttachments = [];
  app.activeRun = null;
  app.conversationDetail = { conversation, messages: [], branches: [] };
});

afterEach(() => {
  cleanup();
  app.selectedConversationId = '';
  app.selectedConnectionId = '';
  app.selectedModelId = '';
  app.messageDraft = '';
  app.pendingAttachments = [];
  app.conversationDetail = null;
  app.effectiveContext = null;
  app.activeRun = null;
  app.online = false;
});

describe('Composer send control', () => {
  it('is the same control while a response runs', async () => {
    // One control that changes what it does, not two controls that swap: a
    // swap detaches the button under a click, and the submission is lost.
    const { container } = render(Composer);
    const idle = container.querySelector('.send-button');
    expect(idle?.getAttribute('aria-label')).toBe('Send message');

    app.activeRun = {
      id: 'run-1', conversation_id: 'c1', branch_id: 'b1', parent_message_id: 'm-user',
      model_connection_id: 'connection', model_id: 'model', status: 'streaming',
      last_sequence: 0, partial_text: '', partial_reasoning: '', created_at_ms: 1, updated_at_ms: 1
    } as unknown as NonNullable<typeof app.activeRun>;
    await tick();

    expect(container.querySelector('.send-button')?.getAttribute('aria-label')).toBe('Stop response');
    expect(container.querySelector('.send-button')).toBe(idle);
  });
});

describe('Composer effective context notice', () => {
  it('shows an over-budget notice without disabling send', () => {
    app.effectiveContext = context('last_run');
    const { container } = render(Composer);

    expect(container.textContent).toContain('The composed context is over its budget; earlier turns will be summarized automatically.');
    expect(app.canSend).toBe(true);
    expect((container.querySelector('.send-button[type="submit"]') as HTMLButtonElement | null)?.disabled).toBe(false);
    expect(container.textContent).not.toContain('230,400');
    expect(container.textContent).not.toContain('shorten or edit this branch');
    expect(container.querySelector('.context-orb')?.getAttribute('aria-label')).toContain('Context usage: 28k / 25k tokens');
  });

  it('reports the context in tokens and keeps the web-search icon out of the composer', () => {
    app.effectiveContext = context('last_run');
    const { container } = render(Composer);

    const orb = container.querySelector('.context-orb');
    expect(orb?.getAttribute('aria-label')).toBe('Context usage: 28k / 25k tokens');
    expect(orb?.textContent).toContain('28k');
    expect(orb?.textContent).not.toContain('KiB');
    // The visible token count has to be inside the accessible name, or the
    // orb trips the label-content-name-mismatch rule.
    expect(orb?.getAttribute('aria-label')).toContain(orb?.textContent ?? '');
    expect(container.querySelector('.web-toggle')).toBeNull();
    expect(container.querySelector('[aria-label*="web search for this conversation"]')).toBeNull();
  });

  it('hides context UI until the server has a measurement', () => {
    app.effectiveContext = context('unavailable');
    const { container } = render(Composer);

    expect(container.querySelector('.context-orb')).toBeNull();
    expect(container.textContent).not.toContain('context is over its budget');
  });

  it('refuses a draft above the server-provided message byte limit', () => {
    app.effectiveContext = context('unavailable');
    app.messageDraft = '💬'.repeat(64 * 1024 + 1);
    const { container } = render(Composer);

    expect(app.messageDraftOverLimit).toBe(true);
    expect(app.canSend).toBe(false);
    expect(container.textContent).toContain('This message exceeds the 256 KiB limit.');
    expect((container.querySelector('.send-button[type="submit"]') as HTMLButtonElement | null)?.disabled).toBe(true);
  });
});
