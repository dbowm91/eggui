<script lang="ts">
  import { libraryAssets, mcpList, type LibraryAsset } from '../../api';
  import { pageSourceValidationError, type CreatePageSourceInput, type PageSource, type PageSourceKind, type PageSourceValidationContext } from '../../space-api';

  let {
    pageId,
    sources,
    loading = false,
    adding = false,
    error = '',
    onAdd,
    onRemove
  }: {
    pageId: string;
    sources: PageSource[];
    loading?: boolean;
    adding?: boolean;
    error?: string;
    onAdd: (input: CreatePageSourceInput, context: PageSourceValidationContext) => Promise<boolean>;
    onRemove: (source: PageSource) => void | Promise<boolean>;
  } = $props();

  let kind = $state<PageSourceKind>('url');
  let ref = $state('');
  let label = $state('');
  let files = $state<LibraryAsset[]>([]);
  let mcpTools = $state<{ ref: string; label: string }[]>([]);
  let loadingOptions = $state(false);
  let loadedLibrary = $state(false);
  let loadedMcp = $state(false);
  let optionsError = $state('');
  let formError = $state('');

  async function loadOptions(nextKind: PageSourceKind) {
    if ((nextKind === 'library_asset' && loadedLibrary) || (nextKind === 'mcp_tool' && loadedMcp)) return;
    loadingOptions = true;
    optionsError = '';
    try {
      if (nextKind === 'library_asset') {
        const rows: LibraryAsset[] = [];
        for (let offset = 0; offset < 1000; offset += 100) {
          const batch = await libraryAssets({ limit: 100, offset });
          rows.push(...batch.filter(asset => asset.deleted_at_ms === null));
          if (batch.length < 100) break;
        }
        files = rows;
        loadedLibrary = true;
      } else if (nextKind === 'mcp_tool') {
        const catalog = await mcpList();
        mcpTools = catalog.available && catalog.enabled
          ? catalog.servers.flatMap(server => server.enabled && server.status === 'ready'
              ? server.tools.filter(tool => tool.state === 'approved' && !tool.changed)
                .map(tool => ({ ref: server.id + '/' + tool.name, label: server.name + ' · ' + tool.name }))
              : [])
          : [];
        loadedMcp = true;
      }
    } catch (cause) {
      optionsError = cause instanceof Error ? cause.message : 'Available sources could not be loaded.';
    } finally {
      loadingOptions = false;
    }
  }

  async function selectKind(nextKind: PageSourceKind) {
    kind = nextKind;
    ref = '';
    formError = '';
    await loadOptions(nextKind);
  }

  async function addSource(event: SubmitEvent) {
    event.preventDefault();
    formError = '';
    const input: CreatePageSourceInput = {
      kind,
      ref: ref.trim(),
      ...(label.trim() ? { label: label.trim() } : {})
    };
    const context: PageSourceValidationContext = {
      libraryAttachmentIds: files.map(asset => asset.attachment_id),
      approvedMcpRefs: mcpTools.map(tool => tool.ref)
    };
    const validationError = pageSourceValidationError(input, context);
    if (validationError) {
      formError = validationError;
      return;
    }
    if (await onAdd(input, context)) {
      ref = '';
      label = '';
    }
  }

  function kindLabel(value: PageSourceKind): string {
    if (value === 'library_asset') return 'Library file';
    if (value === 'mcp_tool') return 'MCP tool';
    return 'URL';
  }
</script>

<section class="page-sources" aria-labelledby="page-sources-title">
  <div class="page-sources-heading">
    <h2 id="page-sources-title">Sources</h2>
    <span>{sources.length} declared</span>
  </div>
  {#if loading}
    <p class="page-sources-muted" role="status">Loading sources…</p>
  {:else if sources.length}
    <ul class="page-source-list" aria-label="Page sources">
      {#each sources as source (source.kind + ':' + source.ref)}
        <li>
          <div class="page-source-copy">
            <strong>{kindLabel(source.kind)}{source.label ? ' · ' + source.label : ''}</strong>
            <code>{source.ref}</code>
          </div>
          <button type="button" aria-label={'Remove source ' + (source.label || source.ref)} onclick={() => void onRemove(source)}>Remove</button>
        </li>
      {/each}
    </ul>
  {:else}
    <p class="page-sources-muted">No sources declared.</p>
  {/if}

  <form class="page-source-form" onsubmit={addSource}>
    <label for={'page-source-kind-' + pageId}>Add source</label>
    <select id={'page-source-kind-' + pageId} aria-label="Source kind" value={kind} onchange={event => void selectKind(event.currentTarget.value as PageSourceKind)}>
      <option value="library_asset">Library file</option>
      <option value="url">URL</option>
      <option value="mcp_tool">Approved MCP tool</option>
    </select>
    {#if kind === 'library_asset'}
      <label class="sr-only" for={'page-source-library-' + pageId}>Library attachment</label>
      <select id={'page-source-library-' + pageId} aria-label="Library attachment" bind:value={ref} disabled={loadingOptions || !files.length}>
        <option value="">{loadingOptions ? 'Loading Library…' : files.length ? 'Choose a file…' : 'No Library files available'}</option>
        {#each files as file (file.attachment_id)}<option value={file.attachment_id}>{file.name}</option>{/each}
      </select>
    {:else if kind === 'mcp_tool'}
      <label class="sr-only" for={'page-source-mcp-' + pageId}>Approved MCP tool</label>
      <select id={'page-source-mcp-' + pageId} aria-label="Approved MCP tool" bind:value={ref} disabled={loadingOptions || !mcpTools.length}>
        <option value="">{loadingOptions ? 'Loading approved tools…' : mcpTools.length ? 'Choose a tool…' : 'No approved MCP tools available'}</option>
        {#each mcpTools as tool (tool.ref)}<option value={tool.ref}>{tool.label}</option>{/each}
      </select>
    {:else}
      <label class="sr-only" for={'page-source-url-' + pageId}>Source URL</label>
      <input id={'page-source-url-' + pageId} aria-label="Source URL" type="url" placeholder="https://example.com/source" bind:value={ref} />
    {/if}
    <label class="sr-only" for={'page-source-label-' + pageId}>Source label (optional)</label>
    <input id={'page-source-label-' + pageId} aria-label="Source label (optional)" placeholder="Optional label" bind:value={label} />
    {#if optionsError}<p class="page-source-error" role="alert">{optionsError}</p>{/if}
    {#if formError}<p class="page-source-error" role="alert">{formError}</p>{/if}
    {#if error}<p class="page-source-error" role="alert">{error}</p>{/if}
    <button type="submit" disabled={adding || loadingOptions || !ref.trim()}>{adding ? 'Adding…' : 'Add source'}</button>
  </form>
</section>

<style>
  .page-sources { min-width: 0; padding: .75rem; border: 1px solid var(--border, rgba(127,127,127,.24)); border-radius: .55rem; }
  .page-sources-heading { display: flex; align-items: center; justify-content: space-between; gap: .5rem; }
  .page-sources h2 { margin: 0; font-size: var(--fs-lg); }
  .page-sources-heading span, .page-sources-muted { color: var(--text-muted, #888); font-size: var(--fs-md); }
  .page-source-list { display: grid; gap: .45rem; margin: .55rem 0; padding: 0; list-style: none; }
  .page-source-list li { display: flex; justify-content: space-between; align-items: center; gap: .5rem; min-width: 0; font-size: var(--fs-md); }
  .page-source-copy { display: grid; min-width: 0; gap: .15rem; }
  .page-source-copy code { overflow-wrap: anywhere; }
  .page-source-list button { flex: 0 0 auto; border: 0; padding: .3rem; color: var(--text-muted, #888); background: transparent; cursor: pointer; }
  .page-source-form { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: center; gap: .4rem; margin-top: .6rem; }
  .page-source-form > label:not(.sr-only) { grid-column: 1 / -1; font-size: var(--fs-md); font-weight: 650; }
  .page-source-form input, .page-source-form select { min-width: 0; border: 1px solid var(--border, rgba(127,127,127,.3)); border-radius: .35rem; padding: .35rem .45rem; color: inherit; background: var(--surface, transparent); }
  .page-source-form button[type="submit"] { grid-column: 1 / -1; justify-self: start; border: 1px solid var(--border, rgba(127,127,127,.3)); border-radius: .35rem; padding: .35rem .6rem; color: inherit; background: var(--surface-hover, transparent); cursor: pointer; }
  .page-source-form button:disabled { opacity: .55; cursor: not-allowed; }
  .page-source-error { grid-column: 1 / -1; margin: 0; color: var(--danger, #b33); font-size: var(--fs-md); }
</style>
