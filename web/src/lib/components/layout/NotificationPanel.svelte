<script lang="ts">
  import { onMount } from 'svelte';
  import { scheduledState } from '../../scheduled-state.svelte';
  import { formatRelativeTime, notificationPreview, notificationSegments } from '../../scheduled';
  import { router } from '../../router.svelte';

  // One panel for both bells. It lives at the app root so a sidebar
  // backdrop-filter containing block cannot clip it.
  const sidebar = $derived(scheduledState.notificationPanelPlacement === 'sidebar');

  function close() {
    scheduledState.notificationPanelOpen = false;
  }

  function manageTasks() {
    close();
    router.navigate('/scheduled');
  }

  function onKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape' && scheduledState.notificationPanelOpen) close();
  }

  function onPointerDown(event: MouseEvent) {
    if (!scheduledState.notificationPanelOpen) return;
    const target = event.target;
    if (!(target instanceof Element)) return;
    if (target.closest('.bell-popover, .bell-nav, .bell-button')) return;
    close();
  }

  onMount(() => {
    window.addEventListener('keydown', onKeydown);
    window.addEventListener('pointerdown', onPointerDown, true);
    return () => {
      window.removeEventListener('keydown', onKeydown);
      window.removeEventListener('pointerdown', onPointerDown, true);
    };
  });
</script>

{#if scheduledState.notificationPanelOpen}
  <div
    class="bell-popover"
    class:is-sidebar={sidebar}
    role="dialog"
    aria-label="Notifications"
  >
    <div class="bell-head">
      <strong>Notifications</strong>
      {#if scheduledState.notifications.length > 0}
        <button
          class="bell-action"
          type="button"
          onclick={() => void scheduledState.markAllRead()}
          disabled={scheduledState.unread === 0}
        >Mark all read</button>
      {/if}
    </div>
    {#if scheduledState.notifications.length === 0}
      <p class="bell-empty">No notifications yet. A scheduled task reports here when it has something to say.</p>
    {:else}
      <ul class="bell-list">
        {#each scheduledState.notifications as record (record.id)}
          <li>
            <button
              class="bell-item"
              class:is-unread={record.read_at_ms === null}
              type="button"
              onclick={() => scheduledState.openNotification(record)}
            >
              <span class="bell-item-head">
                {#if record.read_at_ms === null}<span class="bell-unread-dot" aria-label="Unread"></span>{/if}
                <span class="bell-item-title">{record.title}</span>
                <span class="bell-item-time">{formatRelativeTime(record.created_at_ms)}</span>
              </span>
              <span class="bell-item-body">
                {#each notificationSegments(notificationPreview(record)) as segment, index (index)}
                  {#if segment.kind === 'link'}
                    <a href={segment.value} target="_blank" rel="noopener noreferrer" onclick={event => event.stopPropagation()}>{segment.value}</a>
                  {:else}
                    {segment.value}
                  {/if}
                {/each}
              </span>
              {#if record.task_title}
                <span class="bell-item-task">{record.task_title}</span>
              {/if}
            </button>
          </li>
        {/each}
      </ul>
    {/if}
    <div class="bell-foot">
      <button class="bell-action" type="button" onclick={manageTasks}>Manage tasks</button>
      <button class="bell-action" type="button" onclick={close}>Close</button>
    </div>
  </div>
{/if}

<style>
  .bell-popover {
    position: fixed;
    z-index: 90;
    right: 12px;
    top: calc(var(--topbar-height, 52px) + 8px);
    width: min(380px, calc(100vw - 24px));
    max-height: min(70vh, 560px);
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: 14px;
    background: var(--surface);
    box-shadow: 0 18px 40px rgba(0, 0, 0, 0.22);
    padding: 10px;
    display: grid;
    gap: 8px;
  }

  .bell-popover.is-sidebar {
    right: auto;
    left: 12px;
    bottom: 12px;
    top: auto;
    width: min(360px, calc(100vw - 24px));
  }

  .bell-head,
  .bell-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .bell-action {
    border: none;
    background: none;
    padding: 4px 6px;
    border-radius: 8px;
    font: inherit;
    font-size: var(--fs-md);
    color: var(--accent);
    cursor: pointer;
  }

  .bell-action:hover:not(:disabled) {
    background: var(--surface-raised);
  }

  .bell-action:disabled {
    color: var(--text-muted);
    cursor: default;
  }

  .bell-empty {
    margin: 0;
    padding: 10px 6px;
    color: var(--text-muted);
    font-size: var(--fs-base);
  }

  .bell-list {
    list-style: none;
    margin: 0;
    padding: 0;
    max-height: min(48vh, 380px);
    overflow-y: auto;
    display: grid;
    gap: 2px;
  }

  .bell-item {
    width: 100%;
    display: grid;
    gap: 3px;
    padding: 8px;
    border: none;
    border-radius: 10px;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
  }

  .bell-item:hover {
    background: var(--surface-raised);
  }

  .bell-item.is-unread {
    background: color-mix(in srgb, var(--accent) 8%, transparent);
  }

  .bell-item-head {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .bell-unread-dot {
    width: 6px;
    height: 6px;
    border-radius: 999px;
    background: var(--accent);
    flex: 0 0 auto;
  }

  .bell-item-title {
    font-weight: 600;
    font-size: var(--fs-base);
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .bell-item-time {
    font-size: var(--fs-md);
    color: var(--text-muted);
    flex: 0 0 auto;
  }

  .bell-item-body {
    font-size: var(--fs-md);
    color: var(--text-muted);
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
    overflow-wrap: anywhere;
  }

  .bell-item-body a {
    color: var(--accent);
    text-decoration: underline;
  }

  .bell-item-task {
    font-size: var(--fs-md);
    color: var(--text-muted);
  }
</style>
