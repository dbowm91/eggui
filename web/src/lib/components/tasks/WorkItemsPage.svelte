<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { agentTree, waiveTaskItem } from '../../api';
  import {
    cancelWorkItem,
    listOwnerWorkItems,
    verifyWorkItem,
    type OwnerWorkItemRow,
    type OwnerWorkItemsQuery
  } from '../../work-items';

  let {
    groupId = null,
    state: stateFilter = null,
    itemId = null
  }: { groupId?: string | null; state?: string | null; itemId?: string | null } = $props();

  const PAGE_LIMIT = 25;
  const ROW_HEIGHT = 80;
  const LIST_VIEWPORT_HEIGHT = 512;
  const OVERSCAN = 4;
  const states = ['proposed', 'queued', 'running', 'blocked', 'review', 'failed', 'done', 'cancelled'];
  const verifications = ['unverified', 'verified', 'rejected'];

  let filters = $state(untrack(() => ({
    state: stateFilter && states.includes(stateFilter) ? stateFilter : '',
    assignee: '',
    group: groupId ?? '',
    verification: ''
  })));
  let requestedItemId = $state<string | null>(untrack(() => itemId));
  let requestedNotFound = $state(false);
  let firstLinkEffect = true;
  let rows = $state<OwnerWorkItemRow[]>([]);
  let selectedId = $state<string | null>(null);
  let nextCursor = $state<string | null>(null);
  let loading = $state(false);
  let error = $state('');
  let actionError = $state('');
  let pendingId = $state<string | null>(null);
  let listScrollTop = $state(0);
  let ownerRootAgentId = $state<string | null>(null);
  let listElement = $state<HTMLDivElement | null>(null);
  let requestGeneration = 0;
  let controller: AbortController | null = null;

  const selected = $derived(rows.find(item => item.id === selectedId) ?? null);
  const firstVisible = $derived(Math.max(0, Math.floor(listScrollTop / ROW_HEIGHT) - OVERSCAN));
  const endVisible = $derived(Math.min(
    rows.length,
    Math.ceil((listScrollTop + LIST_VIEWPORT_HEIGHT) / ROW_HEIGHT) + OVERSCAN
  ));
  const visibleRows = $derived(rows.slice(firstVisible, endVisible));
  const activeDescendantId = $derived(
    selectedId && visibleRows.some(item => item.id === selectedId)
      ? 'work-item-option-' + selectedId
      : undefined
  );
  const topSpacer = $derived(firstVisible * ROW_HEIGHT);
  const bottomSpacer = $derived(Math.max(0, (rows.length - endVisible) * ROW_HEIGHT));

  onMount(() => {
    void loadPage(true);
    void resolveOwnerRoot();
    return () => controller?.abort();
  });

  $effect(() => {
    const nextGroup = groupId ?? '';
    const nextState = stateFilter && states.includes(stateFilter) ? stateFilter : '';
    const nextItem = itemId ?? '';
    if (firstLinkEffect) {
      firstLinkEffect = false;
      return;
    }
    untrack(() => {
      filters = { state: nextState, assignee: '', group: nextGroup, verification: '' };
      requestedItemId = nextItem || null;
      void loadPage(true);
    });
  });

  async function resolveOwnerRoot(): Promise<void> {
    try {
      const roots = await agentTree();
      const owner = roots.find(root => root.kind === 'main') ?? roots[0] ?? null;
      ownerRootAgentId = owner?.id ?? null;
    } catch {
      ownerRootAgentId = null;
    }
  }

  function queryFromFilters(): OwnerWorkItemsQuery {
    return {
      state: filters.state || undefined,
      assignee: filters.assignee.trim() || undefined,
      group: filters.group.trim() || undefined,
      verification: filters.verification || undefined,
      limit: PAGE_LIMIT
    };
  }

  function clearFilters(): void {
    filters = { state: '', assignee: '', group: '', verification: '' };
    requestedItemId = null;
    void loadPage(true);
  }

  function revealSelected(id: string): void {
    const index = rows.findIndex(item => item.id === id);
    if (index < 0 || !listElement) return;
    const top = index * ROW_HEIGHT;
    listElement.scrollTop = top;
    listScrollTop = top;
  }

  async function loadUntilRequested(targetId: string): Promise<void> {
    const generation = requestGeneration;
    const maxPages = 200;
    let pages = 0;
    while (generation === requestGeneration && nextCursor && !rows.some(item => item.id === targetId) && pages < maxPages) {
      pages += 1;
      await loadPage(false);
      if (error) return;
    }
    if (generation !== requestGeneration) return;
    if (rows.some(item => item.id === targetId)) {
      selectedId = targetId;
      requestedItemId = null;
      requestedNotFound = false;
      revealSelected(targetId);
    } else {
      requestedItemId = null;
      requestedNotFound = true;
    }
  }

  function onListScroll(event: Event): void {
    listScrollTop = (event.currentTarget as HTMLDivElement).scrollTop;
  }

  function onListKeydown(event: KeyboardEvent): void {
    if (!rows.length) return;
    let index = rows.findIndex(item => item.id === selectedId);
    if (event.key === 'ArrowDown') index = Math.min(rows.length - 1, index + 1);
    else if (event.key === 'ArrowUp') index = Math.max(0, index - 1);
    else if (event.key === 'Home') index = 0;
    else if (event.key === 'End') index = rows.length - 1;
    else return;
    event.preventDefault();
    selectedId = rows[index].id;
    if (listElement) {
      const rowTop = index * ROW_HEIGHT;
      if (rowTop < listElement.scrollTop) listElement.scrollTop = rowTop;
      else if (rowTop + ROW_HEIGHT > listElement.scrollTop + listElement.clientHeight) {
        listElement.scrollTop = rowTop + ROW_HEIGHT - listElement.clientHeight;
      }
      listScrollTop = listElement.scrollTop;
    }
  }

  async function loadPage(reset: boolean): Promise<void> {
    if (!reset && (loading || !nextCursor)) return;
    if (reset) {
      controller?.abort();
      controller = new AbortController();
      requestGeneration += 1;
      requestedNotFound = false;
      rows = [];
      nextCursor = null;
      selectedId = null;
      listScrollTop = 0;
      if (listElement) listElement.scrollTop = 0;
    }
    const generation = requestGeneration;
    const signal = controller?.signal;
    let pendingTarget: string | null = null;
    loading = true;
    error = '';
    try {
      const response = await listOwnerWorkItems({
        ...queryFromFilters(),
        cursor: reset ? undefined : nextCursor ?? undefined
      }, signal);
      if (generation !== requestGeneration) return;
      rows = reset ? response.items : [...rows, ...response.items];
      nextCursor = response.next_cursor;
      const targetId = reset ? requestedItemId : null;
      if (targetId && rows.some(item => item.id === targetId)) {
        selectedId = targetId;
        requestedItemId = null;
        requestedNotFound = false;
        revealSelected(targetId);
      } else {
        if (!selectedId || !rows.some(item => item.id === selectedId)) {
          selectedId = rows[0]?.id ?? null;
        }
        if (targetId) {
          if (nextCursor) pendingTarget = targetId;
          else {
            requestedItemId = null;
            requestedNotFound = true;
          }
        }
      }
    } catch (cause) {
      if (generation === requestGeneration && !(cause instanceof DOMException && cause.name === 'AbortError')) {
        error = cause instanceof Error ? cause.message : 'Work items could not be loaded.';
      }
    } finally {
      if (generation === requestGeneration) loading = false;
    }
    if (pendingTarget && generation === requestGeneration) void loadUntilRequested(pendingTarget);
  }

  async function waive(item: OwnerWorkItemRow): Promise<void> {
    if (pendingId) return;
    pendingId = item.id;
    actionError = '';
    try {
      await waiveTaskItem(item.id);
      await loadPage(true);
    } catch (cause) {
      actionError = cause instanceof Error ? cause.message : 'The work item could not be waived.';
    } finally {
      pendingId = null;
    }
  }

  async function verify(item: OwnerWorkItemRow, decision: 'verified' | 'rejected'): Promise<void> {
    if (pendingId || !ownerRootAgentId) return;
    pendingId = item.id;
    actionError = '';
    try {
      await verifyWorkItem(item.id, ownerRootAgentId, decision);
      await loadPage(true);
    } catch (cause) {
      actionError = cause instanceof Error ? cause.message : 'The work item could not be verified.';
    } finally {
      pendingId = null;
    }
  }

  async function cancel(item: OwnerWorkItemRow): Promise<void> {
    if (pendingId) return;
    pendingId = item.id;
    actionError = '';
    try {
      await cancelWorkItem(item.id);
      await loadPage(true);
    } catch (cause) {
      actionError = cause instanceof Error ? cause.message : 'The work item could not be cancelled.';
    } finally {
      pendingId = null;
    }
  }

  function formatDeadline(value: number | null): string {
    return value === null ? 'No deadline' : new Date(value).toLocaleString();
  }
</script>

<main class="work-items-page" aria-labelledby="work-items-heading">
  <header class="work-items-header">
    <div>
      <h1 id="work-items-heading">Work items</h1>
      <p>Work across your agent tree, with bounded pages and result summaries.</p>
    </div>
    <a href="#/queue">Open owner queue</a>
  </header>

  <form class="work-item-filters" onsubmit={(event) => { event.preventDefault(); requestedItemId = null; void loadPage(true); }}>
    <label>
      State
      <select bind:value={filters.state}>
        <option value="">All states</option>
        {#each states as state (state)}<option value={state}>{state}</option>{/each}
      </select>
    </label>
    <label>
      Assignee ID
      <input bind:value={filters.assignee} autocomplete="off" />
    </label>
    <label>
      Group ID
      <input bind:value={filters.group} autocomplete="off" />
    </label>
    <label>
      Verification
      <select bind:value={filters.verification}>
        <option value="">All verification states</option>
        {#each verifications as verification (verification)}<option value={verification}>{verification}</option>{/each}
      </select>
    </label>
    <button class="btn btn--secondary" type="submit" disabled={loading}>Apply filters</button>
    {#if filters.state || filters.assignee || filters.group || filters.verification}
      <button class="btn btn--secondary" type="button" disabled={loading} onclick={clearFilters}>Clear filters</button>
    {/if}
  </form>

  {#if requestedNotFound}
    <p class="work-items-status" role="status">The linked work item was not found in the current list.</p>
  {/if}

  {#if error}
    <section class="work-items-error" role="alert"><p>{error}</p><button class="btn btn--secondary" type="button" onclick={() => void loadPage(true)}>Retry</button></section>
  {:else if loading && rows.length === 0}
    <p class="work-items-status" role="status" aria-live="polite">Loading work items…</p>
  {:else if rows.length === 0}
    <section class="work-items-empty"><h2>No matching work items</h2><p>Try changing or clearing the filters.</p></section>
  {:else}
    <div class="work-items-layout">
      <section class="work-items-list-section" aria-labelledby="work-items-list-heading">
        <h2 id="work-items-list-heading">Work items <span>({rows.length}{#if nextCursor}+{/if})</span></h2>
        <div class="work-items-list" bind:this={listElement} role="listbox" aria-label="Work items" tabindex="0" aria-activedescendant={activeDescendantId} onscroll={onListScroll} onkeydown={onListKeydown}>
          {#if topSpacer}<div class="work-item-spacer" style={'height: ' + topSpacer + 'px'} aria-hidden="true"></div>{/if}
          {#each visibleRows as item, index (item.id)}
            <div class="work-item-slot" style={'height: ' + ROW_HEIGHT + 'px'}>
              <button id={'work-item-option-' + item.id} class="work-item-choice" type="button" role="option" tabindex="-1" aria-selected={selectedId === item.id} aria-posinset={firstVisible + index + 1} aria-setsize={rows.length} onclick={() => (selectedId = item.id)}>
                <span class="work-item-heading"><strong>{item.title}</strong><span class="work-item-state" data-state={item.state}>{item.state}</span></span>
                <span class="work-item-summary">{item.result_summary ?? item.goal_summary}</span>
                <span class="work-item-meta">{item.group_name} · {item.assignee_name ?? 'Unassigned'} · {item.verification}</span>
              </button>
            </div>
          {/each}
          {#if bottomSpacer}<div class="work-item-spacer" style={'height: ' + bottomSpacer + 'px'} aria-hidden="true"></div>{/if}
        </div>
        {#if nextCursor}
          <button class="btn btn--secondary load-more" type="button" disabled={loading} onclick={() => void loadPage(false)}>{loading ? 'Loading…' : 'Load more'}</button>
        {/if}
      </section>

      {#if selected}
        <aside class="work-item-detail" aria-labelledby="work-item-detail-heading">
          <h2 id="work-item-detail-heading">{selected.title}</h2>
          <p>{selected.goal_summary}</p>
          <dl class="work-item-facts">
            <div><dt>State</dt><dd>{selected.state}</dd></div>
            <div><dt>Group</dt><dd><a href={'#/groups/' + encodeURIComponent(selected.group_id)}>{selected.group_name}</a></dd></div>
            <div><dt>Group lead</dt><dd>{selected.group_lead_agent_name}</dd></div>
            <div><dt>Assignee</dt><dd>{selected.assignee_name ?? 'Unassigned'}</dd></div>
            <div><dt>Budget</dt><dd>{selected.budget_spent_tokens.toLocaleString()} spent · {selected.budget_remaining_tokens.toLocaleString()} remaining</dd></div>
            <div><dt>Deadline</dt><dd>{formatDeadline(selected.deadline_ms)}</dd></div>
            <div><dt>Verification</dt><dd>{selected.verification}</dd></div>
            <div><dt>Updated</dt><dd>{new Date(selected.updated_at_ms).toLocaleString()}</dd></div>
          </dl>

          <section aria-labelledby="work-item-result-heading">
            <h3 id="work-item-result-heading">Result</h3>
            <p>{selected.result_summary ?? 'No result summary is available.'}</p>
            <p class="work-item-counts">{selected.result_claim_count} claims · {selected.result_artifact_count} artifacts · {selected.result_evidence_count} evidence items · {selected.open_question_count} open questions</p>
            {#if selected.result_projection}
              {#if selected.result_projection.claims.length}<h4>Claims</h4><ul>{#each selected.result_projection.claims as claim, index (index)}<li>{claim}</li>{/each}</ul>{/if}
              {#if selected.result_projection.evidence.length}<h4>Evidence</h4><ul>{#each selected.result_projection.evidence as evidence, index (index)}<li>{evidence}</li>{/each}</ul>{/if}
              {#if selected.result_projection.open_questions.length}<h4>Open questions</h4><ul>{#each selected.result_projection.open_questions as question, index (index)}<li>{question}</li>{/each}</ul>{/if}
              {#if selected.result_projection.omitted_count}<p class="work-item-muted">Some result fields were omitted to keep the projection bounded.</p>{/if}
            {/if}
          </section>

          <section aria-labelledby="work-item-artifacts-heading">
            <h3 id="work-item-artifacts-heading">Deliverables</h3>
            <ul class="work-item-artifacts">
              {#if selected.artifact_library_asset_id}<li><a href={'#/space/files?asset=' + encodeURIComponent(selected.artifact_library_asset_id)}>Library asset {selected.artifact_library_asset_id}</a></li>{/if}
              {#if selected.artifact_attachment_id}<li><a href={'/api/v1/attachments/' + encodeURIComponent(selected.artifact_attachment_id)}>Attachment {selected.artifact_attachment_id}</a></li>{/if}
              {#if selected.artifact_coding_artifact_id}<li>Coding artifact ref {selected.artifact_coding_artifact_id}</li>{/if}
              {#if selected.result_projection}
                {#each selected.result_projection.artifacts as artifact, index (index)}<li>{artifact}</li>{/each}
              {/if}
              {#if !selected.artifact_library_asset_id && !selected.artifact_attachment_id && !selected.artifact_coding_artifact_id && !(selected.result_projection?.artifacts.length)}<li>No deliverables recorded.</li>{/if}
            </ul>
          </section>

          {#if selected.state === 'review' || selected.state === 'blocked'}
            <button class="btn btn--secondary" type="button" disabled={pendingId === selected.id} onclick={() => void waive(selected)}>{pendingId === selected.id ? 'Waiving…' : 'Waive verification'}</button>
          {/if}
          {#if selected.state === 'review' && ownerRootAgentId}
            <button class="btn btn--primary" type="button" disabled={pendingId === selected.id} onclick={() => void verify(selected, 'verified')}>{pendingId === selected.id ? 'Working…' : 'Accept result'}</button>
            <button class="btn btn--secondary" type="button" disabled={pendingId === selected.id} onclick={() => void verify(selected, 'rejected')}>{pendingId === selected.id ? 'Working…' : 'Return to queue'}</button>
          {/if}
          {#if selected.state !== 'done' && selected.state !== 'cancelled' && selected.state !== 'failed'}
            <button class="btn btn--secondary" type="button" disabled={pendingId === selected.id} onclick={() => void cancel(selected)}>{pendingId === selected.id ? 'Cancelling…' : 'Cancel item'}</button>
          {/if}
        </aside>
      {/if}
    </div>
    {#if loading && rows.length > 0}<p class="work-items-status" role="status" aria-live="polite">Loading more work items…</p>{/if}
    {#if actionError}<p class="work-items-error" role="alert">{actionError}</p>{/if}
  {/if}
</main>

<style>
  .work-items-page { width: min(100%, 86rem); margin: 0 auto; padding: 1.5rem clamp(1rem, 4vw, 3rem) 3rem; }
  .work-items-header { display: flex; align-items: center; justify-content: space-between; gap: 1rem; flex-wrap: wrap; }
  .work-items-header h1 { margin: .5rem 0 .25rem; }
  /* The queue link is a standalone target beside the heading, not a link
     inside a sentence, so it carries the 24-pixel AA minimum height. */
  .work-items-header > a { display: inline-flex; align-items: center; min-height: 24px; }
  .work-items-header p, .work-item-muted { color: var(--muted); }
  .work-item-filters { display: grid; grid-template-columns: repeat(auto-fit, minmax(10rem, 1fr)); align-items: end; gap: .75rem; margin: 1rem 0; padding: 1rem; border: 1px solid var(--border, #d5d5d5); border-radius: .75rem; }
  .work-item-filters label { display: grid; gap: .35rem; }
  .work-item-filters input, .work-item-filters select { min-height: 2.5rem; width: 100%; }
  .work-items-layout { display: grid; grid-template-columns: minmax(18rem, .9fr) minmax(20rem, 1.1fr); align-items: start; gap: 1rem; }
  .work-items-list-section, .work-item-detail, .work-items-empty, .work-items-error { min-width: 0; padding: 1rem; border: 1px solid var(--border, #d5d5d5); border-radius: .75rem; }
  .work-items-list-section h2 { margin-top: 0; }
  .work-items-list-section h2 span { color: var(--muted); font-size: max(0.85em, var(--fs-md)); font-weight: 400; }
  .work-items-list { height: min(32rem, 65vh); min-height: 18rem; overflow: auto; overscroll-behavior: contain; border: 1px solid var(--border, #d5d5d5); border-radius: .5rem; }
  .work-item-slot { box-sizing: border-box; padding: .25rem; }
  .work-item-choice { display: grid; align-content: center; gap: .2rem; width: 100%; height: 100%; padding: .5rem .65rem; text-align: left; color: inherit; background: transparent; border: 0; border-radius: .4rem; cursor: pointer; }
  .work-item-choice:hover, .work-item-choice[aria-selected="true"] { background: var(--surface-raised, rgba(127, 127, 127, .12)); }
  .work-item-heading { display: flex; align-items: center; justify-content: space-between; gap: .5rem; min-width: 0; }
  .work-item-heading strong, .work-item-summary, .work-item-meta { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .work-item-state { flex: 0 0 auto; padding: .08rem .4rem; border: 1px solid currentColor; border-radius: 99px; font-size: var(--fs-md); text-transform: capitalize; }
  .work-item-summary { color: var(--muted); font-size: var(--fs-lg); }
  .work-item-meta { color: var(--muted); font-size: var(--fs-md); }
  .work-item-detail { position: sticky; top: 1rem; max-height: 80vh; overflow: auto; }
  .work-item-detail h2 { margin-top: 0; overflow-wrap: anywhere; }
  .work-item-detail section { margin-top: 1rem; padding-top: .5rem; border-top: 1px solid var(--border, #d5d5d5); }
  .work-item-facts { display: grid; grid-template-columns: repeat(auto-fit, minmax(9rem, 1fr)); gap: .65rem; }
  .work-item-facts div { min-width: 0; }
  .work-item-facts dt { color: var(--muted); font-size: var(--fs-base); }
  .work-item-facts dd { margin: .15rem 0 0; overflow-wrap: anywhere; }
  .work-item-counts { color: var(--muted); font-size: var(--fs-base); }
  .work-item-artifacts { overflow-wrap: anywhere; }
  .work-items-status { padding: .75rem; }
  .load-more { margin-top: .75rem; }
  .work-item-spacer { pointer-events: none; }
  @media (max-width: 760px) {
    .work-items-layout { grid-template-columns: minmax(0, 1fr); }
    .work-item-detail { position: static; max-height: none; }
  }
</style>
