import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  PET_BUBBLE_FADE_MS,
  PET_BUBBLE_MS,
  PET_SIZE,
  petSnippet,
  petState
} from './pet-state.svelte';

describe('pet state', () => {
  beforeEach(() => {
    localStorage.clear();
    petState.bindings = {};
    petState.bubbles = {};
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('a short message is said in full', () => {
    expect(petSnippet('The build is green.')).toBe('The build is green.');
  });

  it('a long message is cut at a word and never runs on', () => {
    const snippet = petSnippet(
      'The quarterly report is ready and it covers every region we operate in this year, including the two that closed last month.'
    );
    expect(snippet.length).toBeLessThanOrEqual(91);
    expect(snippet.endsWith('…')).toBe(true);
    expect(snippet).not.toContain('  ');
  });

  it('a message with no words says nothing', () => {
    expect(petSnippet('   ')).toBe('');
  });

  it('a bot gets a pet when the pet is opened', () => {
    expect(petState.binding('bot-1').expanded).toBe(false);
    petState.expand('bot-1');
    expect(petState.binding('bot-1').expanded).toBe(true);
    expect(petState.binding('bot-1').spriteId).toBeTruthy();
  });

  it('the pet hides and comes back', () => {
    petState.expand('bot-1');
    petState.minimize('bot-1');
    expect(petState.binding('bot-1').expanded).toBe(false);
    petState.toggle('bot-1');
    expect(petState.binding('bot-1').expanded).toBe(true);
    petState.toggle('bot-1');
    expect(petState.binding('bot-1').expanded).toBe(false);
  });

  it('a pet stays on the screen it is dragged on', () => {
    petState.move('bot-1', -500, -500);
    expect(petState.binding('bot-1').x).toBe(0);
    // The pet may sit at the very top of the screen: the bubble that says
    // over its head moves under the pet when there is no room above.
    expect(petState.binding('bot-1').y).toBe(0);
    petState.move('bot-1', 99999, 99999);
    expect(petState.binding('bot-1').x).toBeLessThanOrEqual(window.innerWidth);
    expect(petState.binding('bot-1').y).toBeLessThanOrEqual(window.innerHeight);
  });

  it('a message rises over the pet and fades away', () => {
    vi.useFakeTimers();
    petState.showBubble('bot-1', 'message-1', 'The build is green.');
    expect(petState.bubbles['bot-1'].text).toBe('The build is green.');
    expect(petState.bubbles['bot-1'].messageId).toBe('message-1');
    vi.advanceTimersByTime(PET_BUBBLE_MS + PET_BUBBLE_FADE_MS);
    expect(petState.bubbles['bot-1']).toBeUndefined();
  });

  it('the pet never says the same message twice', () => {
    petState.showBubble('bot-1', 'message-1', 'First.');
    expect(petState.seenMessage('bot-1')).toBe('message-1');
    petState.noteMessage('bot-1', 'message-2');
    expect(petState.seenMessage('bot-1')).toBe('message-2');
  });

  it('the pets are kept between sessions', () => {
    petState.expand('bot-1');
    petState.move('bot-1', 120, 240);
    petState.flush();
    const saved = JSON.parse(localStorage.getItem('eggui.pets') ?? '{}');
    expect(saved['bot-1'].expanded).toBe(true);
    expect(saved['bot-1'].x).toBe(120);
    expect(saved['bot-1'].y).toBe(240);
  });

  it('a retired bot leaves no pet behind', () => {
    petState.expand('bot-1');
    petState.showBubble('bot-1', 'message-1', 'Gone soon.');
    petState.forget('bot-1');
    expect(petState.binding('bot-1').expanded).toBe(false);
    expect(petState.bubbles['bot-1']).toBeUndefined();
  });

  it('the pet is big enough to see', () => {
    expect(PET_SIZE).toBeGreaterThan(48);
  });
});
