import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { bots, type BotRecord } from '../../api';
import { listPageWatches, setPageWatch, type PageWatch } from '../../space-api';
import PageWatches from './PageWatches.svelte';

vi.mock('../../api', () => ({ bots: vi.fn() }));
vi.mock('../../space-api', () => ({ listPageWatches: vi.fn(), setPageWatch: vi.fn() }));

afterEach(cleanup);

const ada: BotRecord = {
  id: 'bot-ada', name: 'Ada', icon: 'sparkles', color: 'blue', conversation_id: 'chat-ada',
  created_at_ms: 1, folder_id: 'folder-1', instructions: null, last_activity_at_ms: null,
  onboarding: 'complete', owner_context_enabled: true, pause_reason: null, retired_at_ms: null,
  state: 'active', unread_count: 0, updated_at_ms: 1
};
const bob: BotRecord = {
  ...ada, id: 'bot-bob', name: 'Bob', conversation_id: 'chat-bob'
};
const adaWatch: PageWatch = { page_id: 'page-1', bot_id: ada.id, bot_name: ada.name, enabled: true };

beforeEach(() => {
  vi.clearAllMocks();
  vi.mocked(bots).mockResolvedValue([ada, bob]);
  vi.mocked(listPageWatches).mockResolvedValue([adaWatch]);
  vi.mocked(setPageWatch).mockResolvedValue();
});

describe('page watches', () => {
  it('lists every bot with its name and current switch state, including bots without a watch row', async () => {
    render(PageWatches, { props: { pageId: 'page-1' } });

    const adaSwitch = await screen.findByRole('checkbox', { name: 'Notify Ada on this page' }) as HTMLInputElement;
    const bobSwitch = screen.getByRole('checkbox', { name: 'Notify Bob on this page' }) as HTMLInputElement;
    expect(adaSwitch.checked).toBe(true);
    expect(bobSwitch.checked).toBe(false);
    expect(screen.getByRole('list', { name: 'Page bot watches' }).querySelectorAll('li')).toHaveLength(2);
  });

  it('enables an off switch only after setting the watch succeeds', async () => {
    vi.mocked(listPageWatches).mockResolvedValue([]);
    let confirmWatch!: () => void;
    vi.mocked(setPageWatch).mockImplementationOnce(() => new Promise<void>(resolve => { confirmWatch = resolve; }));
    render(PageWatches, { props: { pageId: 'page-1' } });

    const toggle = await screen.findByRole('checkbox', { name: 'Notify Ada on this page' }) as HTMLInputElement;
    expect(toggle.checked).toBe(false);
    await fireEvent.click(toggle);
    expect(setPageWatch).toHaveBeenCalledWith('page-1', ada.id, true);
    expect(toggle.checked).toBe(false);
    expect(toggle.disabled).toBe(true);
    confirmWatch();
    await waitFor(() => expect(toggle.checked).toBe(true));
  });

  it('disables an on switch by setting enabled false', async () => {
    render(PageWatches, { props: { pageId: 'page-1' } });

    const toggle = await screen.findByRole('checkbox', { name: 'Notify Ada on this page' }) as HTMLInputElement;
    expect(toggle.checked).toBe(true);
    await fireEvent.click(toggle);
    expect(setPageWatch).toHaveBeenCalledWith('page-1', ada.id, false);
    await waitFor(() => expect(toggle.checked).toBe(false));
  });

  it('restores the switch and shows one line of error when saving fails', async () => {
    vi.mocked(setPageWatch).mockRejectedValueOnce(new Error('Watch could not be saved.'));
    render(PageWatches, { props: { pageId: 'page-1' } });

    const toggle = await screen.findByRole('checkbox', { name: 'Notify Ada on this page' }) as HTMLInputElement;
    await fireEvent.click(toggle);
    const alert = await screen.findByRole('alert');
    await waitFor(() => expect(toggle.checked).toBe(true));
    expect(alert.textContent).toBe('Watch could not be saved.');
    expect(screen.getAllByRole('alert')).toHaveLength(1);
  });

  it('explains that each bot follows its own instructions, not the page text', async () => {
    render(PageWatches, { props: { pageId: 'page-1' } });

    expect(await screen.findByText('Each bot follows its own instructions; page text does not decide what it does.')).toBeTruthy();
  });

  it('links to the bot settings route', async () => {
    render(PageWatches, { props: { pageId: 'page-1' } });

    const link = await screen.findByRole('link', { name: 'Settings for Ada' });
    expect(link.getAttribute('href')).toBe('#/settings/bots');
  });

  it('shows an empty state when the owner has no bots', async () => {
    vi.mocked(bots).mockResolvedValue([]);
    vi.mocked(listPageWatches).mockResolvedValue([]);
    render(PageWatches, { props: { pageId: 'page-1' } });

    expect(await screen.findByText('No bots to notify yet.')).toBeTruthy();
  });
});
