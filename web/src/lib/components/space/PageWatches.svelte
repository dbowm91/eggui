<script lang="ts">
  import { bots, type BotRecord } from '../../api';
  import { listPageWatches, setPageWatch, type PageWatch } from '../../space-api';

  let { pageId }: { pageId: string } = $props();

  let botRows = $state<BotRecord[]>([]);
  let watchState = $state<Record<string, boolean>>({});
  let pending = $state<Record<string, boolean>>({});
  let loading = $state(true);
  let error = $state('');
  let loadVersion = 0;

  function enabledFor(botId: string): boolean {
    return watchState[botId] === true;
  }

  function errorMessage(cause: unknown, fallback: string): string {
    return cause instanceof Error && cause.message ? cause.message : fallback;
  }

  function loadPageWatches(id: string): void {
    const version = ++loadVersion;
    loading = true;
    botRows = [];
    watchState = {};
    pending = {};
    error = '';

    void Promise.all([bots(), listPageWatches(id)])
      .then(([nextBots, watches]) => {
        if (version !== loadVersion) return;
        botRows = nextBots;
        watchState = Object.fromEntries(
          watches.filter((watch: PageWatch) => watch.page_id === id).map(watch => [watch.bot_id, watch.enabled])
        ) as Record<string, boolean>;
      })
      .catch(cause => {
        if (version === loadVersion) error = errorMessage(cause, 'Bots and page watches could not be loaded.');
      })
      .finally(() => {
        if (version === loadVersion) loading = false;
      });
  }

  $effect(() => {
    loadPageWatches(pageId);
  });

  async function changeWatch(botId: string, enabled: boolean): Promise<void> {
    if (loading || pending[botId]) return;
    const id = pageId;
    const version = loadVersion;
    error = '';
    pending[botId] = true;
    try {
      await setPageWatch(id, botId, enabled);
      if (version === loadVersion && id === pageId) watchState[botId] = enabled;
    } catch (cause) {
      if (version === loadVersion && id === pageId) {
        error = errorMessage(cause, 'This bot’s page watch could not be updated.');
      }
    } finally {
      if (version === loadVersion && id === pageId) delete pending[botId];
    }
  }
</script>

<section class="page-watches" aria-labelledby="page-watches-title">
  <h2 id="page-watches-title">Notify bots</h2>
  <p class="page-watches-explanation">Each bot follows its own instructions; page text does not decide what it does.</p>

  {#if error}
    <p class="page-watches-error" role="alert" title={error}>{error}</p>
  {/if}
  {#if loading}
    <p class="page-watches-muted" role="status">Loading bots…</p>
  {:else if botRows.length}
    <ul class="page-watch-list" aria-label="Page bot watches">
      {#each botRows as bot (bot.id)}
        <li class="page-watch-row" data-bot-id={bot.id}>
          <strong class="page-watch-name">{bot.name}</strong>
          <label class="page-watch-toggle">
            <input
              type="checkbox"
              aria-label={'Notify ' + bot.name + ' on this page'}
              checked={enabledFor(bot.id)}
              disabled={pending[bot.id]}
              onchange={event => {
                const input = event.currentTarget as HTMLInputElement;
                const nextEnabled = input.checked;
                input.checked = enabledFor(bot.id);
                void changeWatch(bot.id, nextEnabled);
              }}
            />
            Notify page
          </label>
          <a class="page-watch-settings" href="#/settings/bots" aria-label={'Settings for ' + bot.name}>Settings</a>
        </li>
      {/each}
    </ul>
  {:else if !error}
    <p class="page-watches-muted">No bots to notify yet.</p>
  {/if}
</section>

<style>
  .page-watches { min-width: 0; padding: .75rem; border: 1px solid var(--border, rgba(127,127,127,.24)); border-radius: .55rem; }
  .page-watches h2 { margin: 0; font-size: var(--fs-lg); }
  .page-watches-explanation, .page-watches-muted { color: var(--text-muted, #888); font-size: var(--fs-md); }
  .page-watches-explanation { margin: .35rem 0 .55rem; }
  .page-watch-list { display: grid; gap: .45rem; margin: .55rem 0 0; padding: 0; list-style: none; }
  .page-watch-row { display: flex; align-items: center; gap: .5rem; min-width: 0; font-size: var(--fs-base); }
  .page-watch-name { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .page-watch-toggle { display: inline-flex; align-items: center; gap: .35rem; margin-left: auto; color: var(--text-muted, #888); font-size: var(--fs-base); }
  .page-watch-toggle input { accent-color: var(--accent, #6c9fff); }
  .page-watch-settings { flex: 0 0 auto; color: inherit; font-size: var(--fs-md); }
  .page-watches-error { margin: .45rem 0; overflow: hidden; color: var(--danger, #b33); font-size: var(--fs-md); text-overflow: ellipsis; white-space: nowrap; }
</style>
