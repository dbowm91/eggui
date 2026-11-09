<script lang="ts">
  import { ArrowLeft, LoaderCircle, SendHorizonal } from '@lucide/svelte';
  import { untrack } from 'svelte';
  import { app } from '../../app-state.svelte';
  import { router } from '../../router.svelte';
  import { formatAbsoluteTimestamp } from '../../format';
  import ProjectIcon from '../layout/ProjectIcon.svelte';
  import ModelPicker from '../chat/ModelPicker.svelte';

  let { folderId }: { folderId: string } = $props();

  let draft = $state('');
  let sentinel = $state<HTMLElement | null>(null);
  let composing = $state(false);

  const folder = $derived(app.folders.find(item => item.id === folderId) ?? null);
  const chats = $derived(app.projectHomeId === folderId ? app.projectHomeChats : []);
  const busy = $derived(app.projectHomeId === folderId && app.projectHomeLoading);
  const exhausted = $derived(app.projectHomeId === folderId && app.projectHomeExhausted);
  const error = $derived(app.projectHomeId === folderId ? app.projectHomeError : '');
  const canSend = $derived(app.canStartChat && draft.trim().length > 0 && !composing);

  // untrack: openProjectHome reads the page state it also resets, and tracking
  // those reads here would re-run the effect on every write.
  $effect(() => {
    const id = folderId;
    untrack(() => void app.openProjectHome(id));
  });

  // Lazy loading: the sentinel loads the next page as it scrolls into view,
  // and the button keeps the same path reachable from the keyboard.
  $effect(() => {
    const target = sentinel;
    if (!target || typeof IntersectionObserver === 'undefined') return;
    const observer = new IntersectionObserver(entries => {
      if (entries.some(entry => entry.isIntersecting)) void app.loadMoreProjectChats();
    }, { rootMargin: '240px' });
    observer.observe(target);
    return () => observer.disconnect();
  });

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    const text = draft.trim();
    if (!text || composing || !app.canStartChat) return;
    composing = true;
    try {
      const started = await app.startProjectChat(folderId, text);
      if (started) draft = '';
    } finally {
      composing = false;
    }
  }

  function onKeydown(event: KeyboardEvent) {
    if (event.key === 'Enter' && !event.shiftKey) {
      event.preventDefault();
      void submit(event as unknown as SubmitEvent);
    }
  }
</script>

<div class="project-home">
  <header class="project-home-header">
    <button class="btn btn--ghost btn--icon" type="button" aria-label="Back to chat" onclick={() => router.navigate('/chat')}>
      <ArrowLeft class="icon" aria-hidden="true" />
    </button>
    <span class="project-home-icon"><ProjectIcon icon={folder?.icon} color={folder?.color} size={20} /></span>
    <div class="project-home-heading">
      <h1>{folder?.name ?? 'Project'}</h1>
      <p>All chats, most recent first</p>
    </div>
  </header>

  <div class="project-home-body">
    {#if !folder}
      <p class="project-home-empty">This project no longer exists.</p>
    {:else if error}
      <p class="project-home-error" role="alert">{error}</p>
      <button class="btn btn--secondary btn--sm" type="button" onclick={() => void app.loadMoreProjectChats()}>Try again</button>
    {:else if !chats.length && !busy}
      <p class="project-home-empty">No chats yet. Start one below.</p>
    {:else}
      <ul class="project-home-list">
        {#each chats as chat (chat.id)}
          <li>
            <button class="project-home-row" type="button" onclick={() => app.openConversation(chat.id)}>
              <span class="project-home-row-title">{chat.title}</span>
              <span class="project-home-row-time">{formatAbsoluteTimestamp(chat.updated_at_ms)}</span>
            </button>
          </li>
        {/each}
      </ul>
      {#if busy}
        <p class="project-home-status" role="status">
          <LoaderCircle class="icon-sm spin" aria-hidden="true" /> Loading chats…
        </p>
      {/if}
      {#if !exhausted && !busy}
        <button class="btn btn--secondary btn--sm project-home-more" type="button" onclick={() => void app.loadMoreProjectChats()}>
          Load more
        </button>
      {/if}
      <div class="project-home-sentinel" bind:this={sentinel} aria-hidden="true"></div>
    {/if}
  </div>

  <div class="project-home-composer">
    <form class="project-composer" onsubmit={submit}>
      <label class="sr-only" for="project-home-draft">New chat message</label>
      <textarea
        id="project-home-draft"
        class="composer-textarea"
        bind:value={draft}
        onkeydown={onKeydown}
        rows="1"
        maxlength="1000000"
        placeholder="Start a new chat in this project…"
        disabled={!app.online || composing}
      ></textarea>
      <div class="project-composer-toolbar">
        <ModelPicker />
        <button class="btn btn--primary project-composer-send" type="submit" disabled={!canSend}>
          {#if composing}<LoaderCircle class="icon-sm spin" aria-hidden="true" />{:else}<SendHorizonal class="icon-sm" aria-hidden="true" />{/if}
          Start chat
        </button>
      </div>
    </form>
    {#if !app.canStartChat}
      <p class="hint">Choose a model to send this message.</p>
    {/if}
  </div>
</div>
