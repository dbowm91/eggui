import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { tick } from 'svelte';

vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return {
    ...actual,
    startRun: vi.fn(),
    conversationMessages: vi.fn(),
    listPets: vi.fn()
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

function petElement(container: HTMLElement): HTMLElement {
  return container.querySelector('.pet') as HTMLElement;
}

describe('pet', () => {
  beforeEach(() => {
    localStorage.clear();
    petState.bindings = {};
    petState.bubbles = {};
    petState.alerts = {};
    petState.working = {};
    petState.runStatus = {};
    petState.messageTick = 0;
    vi.mocked(api.startRun).mockResolvedValue({} as never);
    vi.mocked(api.conversationMessages).mockResolvedValue([]);
    vi.mocked(api.listPets).mockResolvedValue([]);
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
  });

  it('is drawn from its sprite sheet', () => {
    const { container } = render(Pet, { props: { bot: bot() } });
    // The pigeon ships with the app, and it is a sheet rather than pixel art.
    const sheet = container.querySelector('.pet-sprite--atlas');
    expect(sheet).toBeTruthy();
    expect(sheet?.getAttribute('style')).toContain('background-position');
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

  it('the dock is hidden until the owner is near the pet', async () => {
    const { container } = render(Pet, { props: { bot: bot() } });
    const pet = petElement(container);
    expect(pet.classList.contains('is-docked')).toBe(false);
    await fireEvent.pointerEnter(pet);
    expect(pet.classList.contains('is-docked')).toBe(true);
    await fireEvent.pointerLeave(pet);
    expect(pet.classList.contains('is-docked')).toBe(false);
  });

  it('the dock keeps the write and the chat buttons', async () => {
    render(Pet, { props: { bot: bot() } });
    expect(screen.getByRole('button', { name: 'Write to Eggbot' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Open the chat with Eggbot' })).toBeTruthy();
  });

  it('the write button grows the dock into the composer', async () => {
    render(Pet, { props: { bot: bot() } });
    await fireEvent.click(screen.getByRole('button', { name: 'Write to Eggbot' }));
    expect(screen.getByPlaceholderText('Message Eggbot')).toBeTruthy();
  });

  it('a message typed at the pet reaches the bot', async () => {
    render(Pet, { props: { bot: bot() } });
    await fireEvent.click(screen.getByRole('button', { name: 'Write to Eggbot' }));
    const input = screen.getByPlaceholderText('Message Eggbot');
    await fireEvent.input(input, { target: { value: 'What is next?' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Send message' }));
    expect(api.startRun).toHaveBeenCalledWith('conv-1', {
      user_content: 'What is next?',
      model_connection_id: 'connection-1',
      model_id: 'model-1'
    });
  });

  it('the bell only appears when the bot has alerts, and it counts them', async () => {
    render(Pet, { props: { bot: bot() } });
    expect(screen.queryByRole('button', { name: /alerts from Eggbot/ })).toBeNull();
    petState.pushAlert('bot-1', 'message-1', 'The build is green.', 1);
    petState.pushAlert('bot-1', 'message-2', 'The tests pass.', 2);
    await tick();
    const bell = screen.getByRole('button', { name: '2 alerts from Eggbot' });
    expect(bell.textContent).toContain('2');
  });

  it('the notifications are a stack that opens the message they are about', async () => {
    const open = vi.spyOn(app, 'openMessage').mockReturnValue(undefined);
    petState.pushAlert('bot-1', 'message-1', 'The build is green.', 1);
    render(Pet, { props: { bot: bot() } });
    await tick();
    await fireEvent.click(screen.getByRole('button', { name: '1 alert from Eggbot' }));
    // The stack is folded until the owner opens it.
    const stack = screen.getByRole('button', { name: 'Show 1 alert from Eggbot' });
    await fireEvent.click(stack);
    await fireEvent.click(
      screen.getByRole('button', { name: 'Open the message from Eggbot: The build is green.' })
    );
    expect(open).toHaveBeenCalledWith('conv-1', 'message-1');
  });

  it('the chat window shows the conversation and answers in it', async () => {
    vi.mocked(api.conversationMessages).mockResolvedValue([
      { id: 'message-1', role: 'assistant', text: 'The build is green.', created_at_ms: 1 }
    ]);
    render(Pet, { props: { bot: bot() } });
    await fireEvent.click(screen.getByRole('button', { name: 'Open the chat with Eggbot' }));
    await waitFor(() => expect(screen.getByText('The build is green.')).toBeTruthy());
    const input = screen.getByPlaceholderText('Message Eggbot');
    await fireEvent.input(input, { target: { value: 'What is next?' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Send message' }));
    expect(api.startRun).toHaveBeenCalledWith('conv-1', {
      user_content: 'What is next?',
      model_connection_id: 'connection-1',
      model_id: 'model-1'
    });
  });

  it('the window asks for the transcript once, not once per answer', async () => {
    // The server answers with a new list every time, the way a fetch does.
    // A window that kept asking would never stop, so the tenth answer never
    // comes: the test has to fail rather than hang.
    let asked = 0;
    vi.mocked(api.conversationMessages).mockImplementation(async () => {
      asked += 1;
      if (asked > 10) return new Promise(() => {});
      return [{ id: 'message-1', role: 'assistant', text: 'The build is green.', created_at_ms: 1 }];
    });
    render(Pet, { props: { bot: bot() } });
    await fireEvent.click(screen.getByRole('button', { name: 'Open the chat with Eggbot' }));
    await waitFor(() => expect(screen.getByText('The build is green.')).toBeTruthy());
    // A refresh that changes nothing must not start the next one: the
    // window would ask the server for the same transcript for as long as
    // it is open, and the owner could never read the conversation.
    await new Promise(resolve => setTimeout(resolve, 60));
    expect(asked).toBeLessThanOrEqual(2);
  });

  it("the owner's own turn stays in the window while the server catches up", async () => {
    vi.mocked(api.conversationMessages).mockResolvedValue([
      { id: 'message-1', role: 'assistant', text: 'The build is green.', created_at_ms: 1 }
    ]);
    render(Pet, { props: { bot: bot() } });
    await fireEvent.click(screen.getByRole('button', { name: 'Open the chat with Eggbot' }));
    await waitFor(() => expect(screen.getByText('The build is green.')).toBeTruthy());
    const input = screen.getByPlaceholderText('Message Eggbot');
    await fireEvent.input(input, { target: { value: 'What is next?' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Send message' }));
    expect(screen.getByText('What is next?')).toBeTruthy();
    // The server has not stored the turn yet, so the refresh that follows
    // must keep the owner's own turn at the end of the window.
    petState.messageTick += 1;
    await waitFor(() => expect(vi.mocked(api.conversationMessages).mock.calls.length).toBeGreaterThan(1));
    expect(screen.getByText('What is next?')).toBeTruthy();
  });

  it('the pet says the bot is working while it works', async () => {
    render(Pet, { props: { bot: bot() } });
    expect(screen.queryByLabelText('Eggbot is working')).toBeNull();
    petState.setWorking('bot-1', true);
    await tick();
    // The owner is elsewhere: the pet says so over its own head.
    expect(screen.getByLabelText('Eggbot is working')).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: 'Open the chat with Eggbot' }));
    await waitFor(() => expect(screen.getAllByLabelText('Eggbot is working').length).toBeGreaterThan(0));
    petState.setWorking('bot-1', false);
    await tick();
    expect(screen.queryByLabelText('Eggbot is working')).toBeNull();
  });

  it('the window says the turns could not be loaded, and never says there is nothing', async () => {
    vi.mocked(api.conversationMessages).mockRejectedValue(new Error('the server is not there'));
    render(Pet, { props: { bot: bot() } });
    await fireEvent.click(screen.getByRole('button', { name: 'Open the chat with Eggbot' }));
    await waitFor(() => expect(screen.getByText(/could not be loaded/)).toBeTruthy());
    // An empty window that claims there is nothing to read is a lie: the
    // owner has to be able to tell a quiet bot from a broken window.
    expect(screen.queryByText('Nothing here yet.')).toBeNull();
  });

  it('the chat window reads the waiting notifications away', async () => {
    petState.pushAlert('bot-1', 'message-1', 'The build is green.', 1);
    render(Pet, { props: { bot: bot() } });
    await tick();
    await fireEvent.click(screen.getByRole('button', { name: 'Open the chat with Eggbot' }));
    expect(petState.alertsFor('bot-1')).toHaveLength(0);
  });


  it('the messages float over the pet and the input box sits under it', async () => {
    const { container } = render(Pet, { props: { bot: bot() } });
    await fireEvent.click(screen.getByRole('button', { name: 'Open the chat with Eggbot' }));
    const window = container.querySelector('.pet-window') as HTMLElement;
    // The window hangs over the pet: it is pinned to the bottom of it.
    expect(window.getAttribute('style')).toContain('bottom: calc(100% + 10px)');
    // The input box is under the pet, touching it.
    const dock = container.querySelector('.pet-dock') as HTMLElement;
    expect(dock.getAttribute('style')).toBe('top: 70px;');
  });

  it('the messages go under the pet when the pet is too high for them', async () => {
    const { container } = render(Pet, { props: { bot: bot() } });
    // The pet is dragged to the top of the screen, where there is no room
    // for the messages over it.
    petState.move('bot-1', 200, 0);
    await fireEvent.click(screen.getByRole('button', { name: 'Open the chat with Eggbot' }));
    const window = container.querySelector('.pet-window') as HTMLElement;
    // The window is pinned to the top of the pet and reaches down.
    expect(window.getAttribute('style')).toContain('top: calc(100% + 10px)');
    // The input box is below the messages, so it is further down still.
    const dock = container.querySelector('.pet-dock') as HTMLElement;
    expect(dock.getAttribute('style')).toBe('top: 352px;');
  });

  it('the pet can be dragged to the top of the screen', async () => {
    const { container } = render(Pet, { props: { bot: bot() } });
    // The pet may sit at the very top of the screen: the bubble that says
    // over its head moves under the pet when there is no room above.
    petState.move('bot-1', 200, 0);
    await tick();
    expect(petElement(container).getAttribute('style')).toContain('top: 0px');
  });

  it('the bubble says under the pet when the pet is at the top of the screen', async () => {
    // The bubble is as tall as a long answer, so it cannot go over the pet's
    // head when the pet is at the top of the screen.
    vi.spyOn(HTMLElement.prototype, 'offsetHeight', 'get').mockReturnValue(40);
    petState.showBubble('bot-1', 'message-1', 'The build is green.');
    const { container } = render(Pet, { props: { bot: bot() } });
    petState.move('bot-1', 200, 0);
    await tick();
    const bubble = container.querySelector('.pet-bubble') as HTMLElement;
    // The bubble hangs from the bottom of the pet, not from the top of its
    // head, so the whole of it is on the screen.
    expect(bubble.getAttribute('style')).toContain('top: calc(100% + 10px)');
  });

  it('the pet can be hidden from its own menu', async () => {
    petState.expand('bot-1');
    render(Pet, { props: { bot: bot() } });
    await fireEvent.contextMenu(screen.getByRole('button', { name: /^Eggbot's pet/ }));
    const item = await screen.findByRole('menuitem', { name: 'Hide the pet' });
    await fireEvent.click(item);
    expect(petState.binding('bot-1').expanded).toBe(false);
  });

  it('the pet runs while the bot is working', async () => {
    const { container } = render(Pet, { props: { bot: bot() } });
    const sprite = () => container.querySelector('[data-animation]') as HTMLElement;
    expect(sprite().getAttribute('data-animation')).toBe('idle');
    petState.setWorking('bot-1', true);
    await tick();
    expect(sprite().getAttribute('data-animation')).toBe('running');
  });

  it('the pet says so when the run failed', async () => {
    const { container } = render(Pet, { props: { bot: bot() } });
    petState.setRunStatus('bot-1', 'failed');
    await tick();
    const sprite = container.querySelector('[data-animation]') as HTMLElement;
    expect(sprite.getAttribute('data-animation')).toBe('failed');
  });

  it('the pet looks up when something is waiting', async () => {
    const { container } = render(Pet, { props: { bot: bot() } });
    petState.pushAlert('bot-1', 'message-1', 'The build is green.', 1);
    await tick();
    const sprite = container.querySelector('[data-animation]') as HTMLElement;
    expect(sprite.getAttribute('data-animation')).toBe('waiting');
  });

  it('the pet menu offers the list of pets', async () => {
    render(Pet, { props: { bot: bot() } });
    await fireEvent.contextMenu(screen.getByRole('button', { name: /^Eggbot's pet/ }));
    const item = await screen.findByRole('menuitem', { name: 'Choose a pet' });
    await fireEvent.click(item);
    expect(await screen.findByRole('button', { name: 'Pigeon' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Egg' })).toBeTruthy();
  });

  it('the pet menu offers the pets that ship with the app', async () => {
    render(Pet, { props: { bot: bot() } });
    await fireEvent.contextMenu(screen.getByRole('button', { name: /^Eggbot's pet/ }));
    const item = await screen.findByRole('menuitem', { name: 'Choose a pet' });
    await fireEvent.click(item);
    for (const name of ['Percy', 'Inky', 'Ferris the Crab', 'Egg']) {
      expect(await screen.findByRole('button', { name })).toBeTruthy();
    }
  });

  it('the owner gives the bot one of the pets that ship', async () => {
    render(Pet, { props: { bot: bot() } });
    await fireEvent.contextMenu(screen.getByRole('button', { name: /^Eggbot's pet/ }));
    const item = await screen.findByRole('menuitem', { name: 'Choose a pet' });
    await fireEvent.click(item);
    await fireEvent.click(await screen.findByRole('button', { name: 'Ferris the Crab' }));
    expect(petState.binding('bot-1').spriteId).toBe('ferris-the-crab');
  });

  it('the owner picks the pet the bot has', async () => {
    render(Pet, { props: { bot: bot() } });
    await fireEvent.contextMenu(screen.getByRole('button', { name: /^Eggbot's pet/ }));
    const item = await screen.findByRole('menuitem', { name: 'Choose a pet' });
    await fireEvent.click(item);
    await fireEvent.click(await screen.findByRole('button', { name: 'Egg' }));
    expect(petState.binding('bot-1').spriteId).toBe('egg');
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
