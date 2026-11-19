import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';

vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return {
    ...actual,
    startRun: vi.fn()
  };
});

import Pet from './Pet.svelte';
import * as api from '../../api';
import { app } from '../../app-state.svelte';
import { petState } from '../../pets/pet-state.svelte';
import type { BotRecord } from '../../api';

function bot(overrides: Partial<BotRecord> = {}): BotRecord {
  return {
    id: 'bot-1',
    name: 'Eggbot',
    conversation_id: 'conv-1',
    model_connection_id: 'connection-1',
    model_id: 'model-1',
    ...overrides
  } as BotRecord;
}

describe('pet', () => {
  beforeEach(() => {
    localStorage.clear();
    petState.bindings = {};
    petState.bubbles = {};
    vi.mocked(api.startRun).mockResolvedValue({} as never);
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
  });

  it('is drawn in pixel art', () => {
    const { container } = render(Pet, { props: { bot: bot() } });
    const svg = container.querySelector('svg');
    expect(svg).toBeTruthy();
    expect(svg?.querySelectorAll('rect').length).toBeGreaterThan(0);
  });

  it('says a message over its head', () => {
    petState.showBubble('bot-1', 'message-1', 'The build is green.');
    render(Pet, { props: { bot: bot() } });
    expect(screen.getByText('The build is green.')).toBeTruthy();
  });

  it('the message opens the bot chat at that message', async () => {
    const open = vi.spyOn(app, 'openMessage').mockReturnValue(undefined);
    petState.showBubble('bot-1', 'message-1', 'The build is green.');
    render(Pet, { props: { bot: bot() } });
    await fireEvent.click(screen.getByText('The build is green.'));
    expect(open).toHaveBeenCalledWith('conv-1', 'message-1');
  });

  it('the composer is hidden until the owner is near the pet', async () => {
    const { container } = render(Pet, { props: { bot: bot() } });
    const pet = container.querySelector('.pet') as HTMLElement;
    expect(pet.classList.contains('is-open')).toBe(false);
    await fireEvent.pointerEnter(pet);
    expect(pet.classList.contains('is-open')).toBe(true);
    await fireEvent.pointerLeave(pet);
    expect(pet.classList.contains('is-open')).toBe(false);
  });

  it('a message typed at the pet reaches the bot', async () => {
    render(Pet, { props: { bot: bot() } });
    const input = screen.getByPlaceholderText('Message Eggbot');
    await fireEvent.input(input, { target: { value: 'What is next?' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Send' }));
    expect(api.startRun).toHaveBeenCalledWith('conv-1', {
      user_content: 'What is next?',
      model_connection_id: 'connection-1',
      model_id: 'model-1'
    });
  });

  it('the pet can be hidden', async () => {
    petState.expand('bot-1');
    render(Pet, { props: { bot: bot() } });
    await fireEvent.click(screen.getByRole('button', { name: "Hide Eggbot's pet" }));
    expect(petState.binding('bot-1').expanded).toBe(false);
  });

  it('the pet can be dragged', async () => {
    render(Pet, { props: { bot: bot() } });
    const sprite = screen.getByRole('button', { name: /^Eggbot's pet/ });
    const before = petState.binding('bot-1').x;
    await fireEvent.pointerDown(sprite, { button: 0, clientX: 10, clientY: 10, pointerId: 1 });
    await fireEvent.pointerMove(sprite, { clientX: 200, clientY: 300, pointerId: 1 });
    await fireEvent.pointerUp(sprite, { clientX: 200, clientY: 300, pointerId: 1 });
    expect(petState.binding('bot-1').x).not.toBe(before);
  });

  it('the pet moves with the arrow keys', async () => {
    render(Pet, { props: { bot: bot() } });
    const sprite = screen.getByRole('button', { name: /^Eggbot's pet/ });
    await fireEvent.keyDown(sprite, { key: 'ArrowRight' });
    expect(petState.binding('bot-1').x).toBeGreaterThan(0);
  });
});
