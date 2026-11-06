<script lang="ts">
  import { onMount, tick } from 'svelte';
  import MarkdownIt from 'markdown-it';
  import DOMPurify from 'dompurify';
  import hljs from 'highlight.js/lib/core';
  import javascript from 'highlight.js/lib/languages/javascript';
  import json from 'highlight.js/lib/languages/json';
  import python from 'highlight.js/lib/languages/python';
  import rust from 'highlight.js/lib/languages/rust';
  import typescript from 'highlight.js/lib/languages/typescript';
  import katex from 'katex';
  import texmath from 'markdown-it-texmath';
  import 'highlight.js/styles/github-dark.css';
  import 'katex/dist/katex.min.css';
  import 'markdown-it-texmath/css/texmath.css';
  import {
    checkConnection,
    connections as fetchConnections,
    conversations as fetchConversations,
    searchMessages,
    rebuildSearchIndex,
    folders as fetchFolders,
    createFolder as createFolderApi,
    updateOrganization,
    assignFolder,
    unfileConversation,
    getDraft,
    saveDraft as saveDraftApi,
    clearDraft as clearDraftApi,
    exportBundle,
    importBundle,
    conversation as fetchConversation,
    createConversation,
    editMessage as createEditMessage,
    generateFromMessage,
    regenerateMessage,
    selectBranch,
    cancelRun,
    deleteConnection,
    health,
    latestRun,
    models as fetchModels,
    saveConnection,
    uploadAttachment,
    deleteAttachment,
    eggsearchStatus,
    searchWeb,
    conversationEvidence,
    fetchEvidence,
    patchConversation,
    retryRun as createRetryRun,
    startRun,
    streamRunEvents,
    type Conversation,
    type ConversationDetail,
    type Connection,
    type ConnectionInput,
    type Model,
    type SearchResult,
    type Folder,
    type PortableBundle,
    type Attachment,
    type WebEvidence
  } from './lib/api';

  let online = $state(false);
  let view = $state<'connections' | 'chat'>('chat');
  let pageError = $state('');
  let notice = $state('');
  let saving = $state(false);
  let connections = $state<Connection[]>([]);
  let modelsByConnection = $state<Record<string, Model[]>>({});
  let checkingId = $state('');
  let editingId = $state('');
  let editingHasCredentials = $state(false);
  let defaultModel = $state('');
  let favoriteModels = $state<string[]>([]);
  let conversations = $state<Conversation[]>([]);
  let folders = $state<Folder[]>([]);
  let searchQuery = $state('');
  let searchResults = $state<SearchResult[]>([]);
  let searchOffset = $state(0);
  let searchHasMore = $state(false);
  let searchError = $state('');
  let showArchived = $state(false);
  let folderNameDraft = $state('');
  let draftSaveTimer: ReturnType<typeof setTimeout> | undefined;
  let importFile = $state<File | null>(null);
  let importBundleDraft = $state<PortableBundle | null>(null);
  let importMode = $state<'merge' | 'replace'>('merge');
  let importPreview = $state('');
  let selectedConversationId = $state('');
  let conversationDetail = $state<ConversationDetail | null>(null);
  let selectedConnectionId = $state('');
  let selectedModelId = $state('');
  let messageDraft = $state('');
  let activeRun = $state<import('./lib/api').Run | null>(null);
  let liveText = $state('');
  let liveReasoning = $state('');
  let bufferedText = '';
  let bufferedReasoning = '';
  let renderScheduled = false;
  let messageListElement = $state<HTMLDivElement | undefined>(undefined);
  let autoFollowOutput = true;
  const monitorControllers = new Map<string, AbortController>();
  let stopping = $state(false);
  let usage = $state<{ input: number | null; output: number | null }>({ input: null, output: null });
  let editingTitle = $state(false);
  let titleDraft = $state('');
  let editingMessageId = $state('');
  let pendingAttachments = $state<Attachment[]>([]);
  let uploadProgress = $state<Record<string, number>>({});
  let eggsearchEnabled = $state(false);
  let instructionsOpen = $state(false);
  let instructionsDraft = $state('');
  let instructionsSaving = $state(false);
  let toolActivity = $state('');
  let webSearchQuery = $state('');
  let webSearchBusy = $state(false);
  let webEvidence = $state<WebEvidence[]>([]);
  let selectedEvidenceIds = $state<string[]>([]);
  let webWarnings = $state<string[]>([]);
  let contextBytes = $derived(new TextEncoder().encode(JSON.stringify((conversationDetail?.messages ?? []).filter(item => item.role === 'user' || item.role === 'assistant').map(item => ({ role: item.role, content: messageContent(item.content_json) })))).length);

  hljs.registerLanguage('javascript', javascript);
  hljs.registerLanguage('js', javascript);
  hljs.registerLanguage('json', json);
  hljs.registerLanguage('python', python);
  hljs.registerLanguage('rust', rust);
  hljs.registerLanguage('typescript', typescript);

  const markdown = new MarkdownIt({
    html: false,
    linkify: false,
    breaks: true,
    highlight: (code, language) => language && hljs.getLanguage(language)
      ? hljs.highlight(code, { language, ignoreIllegals: true }).value
      : hljs.highlightAuto(code).value
  }).use(texmath, { engine: katex, delimiters: 'dollars', katexOptions: { trust: false, throwOnError: false } });
  const defaultFence = markdown.renderer.rules.fence!;
  markdown.renderer.rules.fence = (tokens, index, options, env, self) => `<div class="code-block"><button type="button" class="code-copy" data-copy-code>Copy code</button>${defaultFence(tokens, index, options, env, self)}</div>`;
  let form = $state({ name: '', base_url: 'http://127.0.0.1:11434/v1', models_url: '', api_key_env: '', api_key: '', clear_credentials: false, send_opencode_session: false });

  onMount(() => {
    const onCodeClick = (event: MouseEvent) => { void copyCode(event); };
    document.addEventListener('click', onCodeClick);
    defaultModel = localStorage.getItem('eggui.defaultModel') ?? '';
    try { favoriteModels = JSON.parse(localStorage.getItem('eggui.favoriteModels') ?? '[]') as string[]; } catch { favoriteModels = []; }
    health().then(async () => {
      online = true;
      await Promise.all([loadConnections(), loadConversationList(), loadFolders(), eggsearchStatus().then(status => { eggsearchEnabled = status.enabled; }).catch(() => {})]);
    }).catch((cause: unknown) => {
      pageError = cause instanceof Error ? cause.message : 'EggUI could not reach its local server.';
    });
    return () => document.removeEventListener('click', onCodeClick);
  });

  async function loadConnections() {
    try {
      connections = await fetchConnections();
      applySavedDefault();
      for (const connection of connections) {
        try {
          const cached = localStorage.getItem(`eggui.models.${connection.id}`);
          if (cached) modelsByConnection[connection.id] = JSON.parse(cached) as Model[];
        } catch { /* A stale local catalog is ignored. */ }
      }
      pageError = '';
    } catch (cause) {
      pageError = message(cause);
    }
  }

  function applySavedDefault() {
    if (selectedConnectionId) return;
    const separator = defaultModel.indexOf(':');
    if (separator <= 0) return;
    const connectionId = defaultModel.slice(0, separator);
    const modelId = defaultModel.slice(separator + 1);
    if (!modelId || !connections.some(item => item.id === connectionId)) return;
    selectedConnectionId = connectionId;
    selectedModelId = modelId;
  }

  async function loadConversationList() {
    try { conversations = await fetchConversations(showArchived); }
    catch (cause) { pageError = message(cause); }
  }

  async function loadFolders() {
    try { folders = await fetchFolders(); } catch (cause) { pageError = message(cause); }
  }

  async function searchHistory(event: SubmitEvent) {
    event.preventDefault();
    if (!searchQuery.trim()) { searchResults = []; return; }
    try { searchError = ''; searchOffset = 0; searchResults = await searchMessages(searchQuery, 0, showArchived); searchHasMore = searchResults.length === 20; }
    catch (cause) { searchError = message(cause); }
  }

  async function moreSearchResults() {
    if (!searchQuery.trim()) return;
    try { searchOffset += 20; const next = await searchMessages(searchQuery, searchOffset, showArchived); searchResults = [...searchResults, ...next]; searchHasMore = next.length === 20; }
    catch (cause) { searchError = message(cause); }
  }

  async function repairSearchIndex() {
    try { await rebuildSearchIndex(); notice = 'Local search index rebuilt.'; searchError = ''; }
    catch (cause) { searchError = message(cause); }
  }

  async function openSearchResult(result: SearchResult) {
    await selectConversation(result.conversation_id);
    if (conversationDetail?.conversation.selected_branch_id !== result.branch_id) {
      await activateBranch(result.branch_id);
    }
    await tick();
    document.getElementById(`message-${result.message_id}`)?.scrollIntoView({ block: 'center' });
  }

  async function togglePinned() {
    if (!conversationDetail) return;
    try {
      await updateOrganization(conversationDetail.conversation.id, { pinned: !conversationDetail.conversation.pinned });
      conversationDetail = await fetchConversation(conversationDetail.conversation.id);
      await loadConversationList();
    } catch (cause) { pageError = message(cause); }
  }

  async function toggleArchived() {
    if (!conversationDetail) return;
    try {
      const id = conversationDetail.conversation.id;
      const wasArchived = conversationDetail.conversation.archived;
      await updateOrganization(id, { archived: !wasArchived });
      conversationDetail = await fetchConversation(id);
      await loadConversationList();
      if (!wasArchived && conversationDetail.conversation.archived && !showArchived) {
        for (const controller of monitorControllers.values()) controller.abort();
        monitorControllers.clear();
        selectedConversationId = '';
        conversationDetail = null;
        activeRun = null;
        liveText = '';
        liveReasoning = '';
        toolActivity = '';
        webEvidence = [];
        selectedEvidenceIds = [];
      }
    } catch (cause) { pageError = message(cause); }
  }

  async function moveToFolder(event: Event) {
    if (!conversationDetail) return;
    const id = conversationDetail.conversation.id;
    const folderId = (event.currentTarget as HTMLSelectElement).value;
    try {
      if (folderId) await assignFolder(id, folderId); else await unfileConversation(id);
      conversationDetail = await fetchConversation(id);
      await loadConversationList();
    } catch (cause) { pageError = message(cause); }
  }

  async function makeFolder(event: SubmitEvent) {
    event.preventDefault();
    try { await createFolderApi(folderNameDraft); folderNameDraft = ''; await loadFolders(); }
    catch (cause) { pageError = message(cause); }
  }

  async function downloadExport() {
    try {
      const bundle = await exportBundle();
      const url = URL.createObjectURL(new Blob([JSON.stringify(bundle, null, 2)], { type: 'application/json' }));
      const link = document.createElement('a');
      link.href = url;
      link.download = `eggui-export-${new Date().toISOString().slice(0, 10)}.json`;
      link.click();
      URL.revokeObjectURL(url);
      notice = 'Conversation export downloaded.';
    } catch (cause) { pageError = message(cause); }
  }

  async function selectImportFile(event: Event) {
    importPreview = '';
    importBundleDraft = null;
    importFile = (event.currentTarget as HTMLInputElement).files?.[0] ?? null;
  }

  async function preflightImport(event: SubmitEvent) {
    event.preventDefault();
    if (!importFile) return;
    if (importFile.size > 32 * 1024 * 1024) { pageError = 'Import files are limited to 32 MiB.'; return; }
    try {
      const bundle = JSON.parse(await importFile.text()) as PortableBundle;
      const result = await importBundle(bundle, importMode, true);
      importBundleDraft = bundle;
      const p = result.preview;
      importPreview = `${p.conversations} conversations, ${p.branches} branches, ${p.messages} messages, ${p.runs} runs; ${p.existing_id_conflicts} conversation ID conflicts will be remapped.`;
      pageError = '';
    } catch (cause) { pageError = message(cause); }
  }

  async function applyImport() {
    if (!importBundleDraft) return;
    try {
      await importBundle(importBundleDraft, importMode, false);
      importBundleDraft = null;
      importPreview = 'Import complete. Existing records were preserved according to the selected mode.';
      if (importMode === 'replace') { selectedConversationId = ''; conversationDetail = null; webEvidence = []; selectedEvidenceIds = []; }
      await Promise.all([loadConversationList(), loadFolders()]);
    } catch (cause) { pageError = message(cause); }
  }

  async function newConversation() {
    try {
      const created = await createConversation();
      conversations = [created, ...conversations];
      await selectConversation(created.id);
      view = 'chat';
    } catch (cause) { pageError = message(cause); }
  }

  async function selectConversation(id: string) {
    for (const controller of monitorControllers.values()) controller.abort();
    monitorControllers.clear();
    selectedConversationId = id;
    conversationDetail = null;
    webEvidence = [];
    selectedEvidenceIds = [];
    activeRun = null;
    messageDraft = localStorage.getItem(`eggui.draft.${id}`) ?? '';
    try { pendingAttachments = JSON.parse(localStorage.getItem(`eggui.attachments.${id}`) ?? '[]') as Attachment[]; } catch { pendingAttachments = []; }
    try {
      conversationDetail = await fetchConversation(id);
      instructionsDraft = conversationDetail.conversation.instructions ?? '';
      webEvidence = await conversationEvidence(id).catch(() => []);
      const savedDraft = await getDraft(id);
      if (savedDraft?.content) messageDraft = savedDraft.content;
      await tick();
      scrollToLatest();
      const previousRun = await latestRun(id);
      if (previousRun) {
        selectedConnectionId = previousRun.model_connection_id;
        selectedModelId = previousRun.model_id;
        liveText = previousRun.partial_text;
        liveReasoning = previousRun.partial_reasoning;
        activeRun = previousRun;
        if (previousRun.status !== 'completed') {
          if (!['cancelled', 'failed', 'interrupted'].includes(previousRun.status)) void monitorRun(previousRun);
        }
        await tick();
        scrollToLatest();
      }
    }
    catch (cause) { pageError = message(cause); }
  }

  function saveDraft(event: Event) {
    if (!selectedConversationId) return;
    const id = selectedConversationId;
    const content = (event.currentTarget as HTMLTextAreaElement).value;
    localStorage.setItem(`eggui.draft.${id}`, content);
    if (draftSaveTimer) clearTimeout(draftSaveTimer);
    draftSaveTimer = setTimeout(() => { void saveDraftApi(id, content).catch(() => {}); }, 300);
  }

  async function saveTitle(event: SubmitEvent) {
    event.preventDefault();
    if (!selectedConversationId || !titleDraft.trim()) return;
    try {
      await patchConversation(selectedConversationId, { title: titleDraft.trim() });
      conversationDetail = await fetchConversation(selectedConversationId);
      await tick();
      scrollToLatest();
      await loadConversationList();
      editingTitle = false;
    } catch (cause) { pageError = message(cause); }
  }

  async function saveInstructions(event: SubmitEvent) {
    event.preventDefault();
    if (!selectedConversationId) return;
    instructionsSaving = true;
    pageError = '';
    try {
      await patchConversation(selectedConversationId, { instructions: instructionsDraft });
      conversationDetail = await fetchConversation(selectedConversationId);
      instructionsDraft = conversationDetail.conversation.instructions ?? '';
      notice = 'Instructions saved.';
    } catch (cause) {
      pageError = message(cause);
    } finally {
      instructionsSaving = false;
    }
  }

  async function toggleModelWebSearch(checked: boolean) {
    if (!selectedConversationId || !eggsearchEnabled) return;
    pageError = '';
    try {
      await patchConversation(selectedConversationId, { model_web_search: checked });
      conversationDetail = await fetchConversation(selectedConversationId);
    } catch (cause) {
      pageError = message(cause);
    }
  }

  async function loadModels() {
    const connection = connections.find(item => item.id === selectedConnectionId);
    if (!connection) return;
    checkingId = connection.id;
    try {
      modelsByConnection[connection.id] = await fetchModels(connection.id);
      localStorage.setItem(`eggui.models.${connection.id}`, JSON.stringify(modelsByConnection[connection.id]));
      if (!selectedModelId && modelsByConnection[connection.id].length) {
        const preferred = defaultModel.startsWith(`${connection.id}:`) ? defaultModel.slice(connection.id.length + 1) : '';
        selectedModelId = modelsByConnection[connection.id].some(item => item.id === preferred) ? preferred : modelsByConnection[connection.id][0].id;
      }
    } catch (cause) { pageError = message(cause); }
    finally { checkingId = ''; }
  }

  async function sendMessage(event?: SubmitEvent) {
    event?.preventDefault();
    if (!selectedConversationId || !selectedConnectionId || !selectedModelId || !messageDraft.trim() || (activeRun && !['completed', 'cancelled', 'failed', 'interrupted'].includes(activeRun.status))) return;
    pageError = '';
    try {
      let run: import('./lib/api').Run;
      if (editingMessageId) {
        const branch = await createEditMessage(selectedConversationId, editingMessageId, messageDraft);
        conversationDetail = await fetchConversation(selectedConversationId);
        run = await generateFromMessage(branch.tip_message_id!, selectedConnectionId, selectedModelId);
        editingMessageId = '';
      } else {
        run = await startRun(selectedConversationId, { user_content: messageDraft, attachment_ids: pendingAttachments.map(item => item.id), evidence_ids: selectedEvidenceIds, model_connection_id: selectedConnectionId, model_id: selectedModelId });
      }
      localStorage.removeItem(`eggui.draft.${selectedConversationId}`);
      if (draftSaveTimer) clearTimeout(draftSaveTimer);
      await clearDraftApi(selectedConversationId);
      activeRun = run;
      liveText = '';
      liveReasoning = '';
      usage = { input: null, output: null };
      messageDraft = '';
      pendingAttachments = [];
      localStorage.removeItem(`eggui.attachments.${selectedConversationId}`);
      conversationDetail = await fetchConversation(selectedConversationId);
      await tick();
      void monitorRun(run);
    } catch (cause) { pageError = message(cause); }
  }

  async function runWebSearch(event: SubmitEvent) {
    event.preventDefault();
    if (!selectedConversationId || !webSearchQuery.trim() || !eggsearchEnabled) return;
    webSearchBusy = true; webWarnings = []; pageError = '';
    try {
      const response = await searchWeb(selectedConversationId, webSearchQuery);
      webEvidence = response.results;
      webWarnings = response.warnings;
      selectedEvidenceIds = [];
    } catch (cause) { pageError = message(cause); }
    finally { webSearchBusy = false; }
  }

  async function fetchWebSource(id: string) {
    if (!selectedConversationId) return;
    webSearchBusy = true; pageError = '';
    try {
      const fetched = await fetchEvidence(selectedConversationId, id);
      webEvidence = webEvidence.map(item => item.id === fetched.id ? fetched : item);
    } catch (cause) { pageError = message(cause); }
    finally { webSearchBusy = false; }
  }

  function toggleEvidence(id: string) {
    selectedEvidenceIds = selectedEvidenceIds.includes(id) ? selectedEvidenceIds.filter(item => item !== id) : [...selectedEvidenceIds, id].slice(0, 5);
  }

  async function uploadFiles(files: FileList | File[]) {
    if (!selectedConversationId) return;
    for (const file of Array.from(files)) {
      try {
        uploadProgress = { ...uploadProgress, [file.name]: 0 };
        const attachment = await uploadAttachment(file, percent => { uploadProgress = { ...uploadProgress, [file.name]: percent }; });
        pendingAttachments = [...pendingAttachments, attachment];
        localStorage.setItem(`eggui.attachments.${selectedConversationId}`, JSON.stringify(pendingAttachments));
      } catch (cause) { pageError = message(cause); }
      finally { const next = { ...uploadProgress }; delete next[file.name]; uploadProgress = next; }
    }
  }

  async function addAttachments(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    await uploadFiles(Array.from(input.files ?? []));
    input.value = '';
  }

  function dropAttachments(event: DragEvent) {
    event.preventDefault();
    if (event.dataTransfer?.files.length) void uploadFiles(event.dataTransfer.files);
  }

  async function removePendingAttachment(id: string) {
    try {
      await deleteAttachment(id);
      pendingAttachments = pendingAttachments.filter(item => item.id !== id);
      if (selectedConversationId) localStorage.setItem(`eggui.attachments.${selectedConversationId}`, JSON.stringify(pendingAttachments));
    } catch (cause) { pageError = message(cause); }
  }

  async function retryLastRun() {
    if (!activeRun || activeRun.status !== 'failed') return;
    pageError = '';
    try {
      const run = await createRetryRun(activeRun.id);
      activeRun = run;
      liveText = '';
      liveReasoning = '';
      usage = { input: null, output: null };
      await tick();
      void monitorRun(run);
    } catch (cause) { pageError = message(cause); }
  }

  async function editPrompt(id: string, content: string) {
    editingMessageId = id;
    messageDraft = content;
    await tick();
    document.querySelector<HTMLTextAreaElement>('.composer textarea')?.focus();
  }

  async function regenerate(id: string) {
    if (!selectedConnectionId || !selectedModelId) { pageError = 'Choose a connection and model before regenerating.'; return; }
    try {
      const run = await regenerateMessage(id, selectedConnectionId, selectedModelId);
      activeRun = run;
      liveText = '';
      liveReasoning = '';
      usage = { input: null, output: null };
      conversationDetail = await fetchConversation(selectedConversationId);
      await tick();
      void monitorRun(run);
    } catch (cause) { pageError = message(cause); }
  }

  async function changeBranch(event: Event) {
    if (!selectedConversationId || !conversationDetail) return;
    const branchId = (event.currentTarget as HTMLSelectElement).value;
    await activateBranch(branchId);
  }

  async function activateBranch(branchId: string) {
    if (!selectedConversationId || !conversationDetail) return;
    try {
      const oldRunId = activeRun?.id;
      if (oldRunId) {
        monitorControllers.get(oldRunId)?.abort();
        monitorControllers.delete(oldRunId);
      }
      activeRun = null;
      liveText = '';
      liveReasoning = '';
      toolActivity = '';
      await selectBranch(selectedConversationId, branchId);
      conversationDetail = await fetchConversation(selectedConversationId);
      const branchRun = await latestRun(selectedConversationId);
      if (branchRun) {
        activeRun = branchRun;
        selectedConnectionId = branchRun.model_connection_id;
        selectedModelId = branchRun.model_id;
        liveText = branchRun.partial_text;
        liveReasoning = branchRun.partial_reasoning;
        if (!['completed', 'cancelled', 'failed', 'interrupted'].includes(branchRun.status)) void monitorRun(branchRun);
      }
      await tick();
      scrollToLatest();
    } catch (cause) { pageError = message(cause); }
  }

  async function monitorRun(run: import('./lib/api').Run) {
    if (monitorControllers.has(run.id)) return;
    toolActivity = '';
    let cursor = run.last_sequence;
    let attempts = 0;
    while (activeRun?.id === run.id && !['completed', 'cancelled', 'failed', 'interrupted'].includes(activeRun.status)) {
      const controller = new AbortController();
      monitorControllers.set(run.id, controller);
      try {
        attempts = 0;
        const received = await streamRunEvents(run.id, cursor, controller.signal, item => {
          if (activeRun?.id !== run.id) return;
          cursor = item.sequence;
          if (item.event.type === 'completed') { flushLiveText(); activeRun = { ...activeRun!, status: 'completed', last_sequence: cursor }; }
          else if (item.event.type === 'cancelled') { flushLiveText(); activeRun = { ...activeRun!, status: 'cancelled', last_sequence: cursor }; }
          else if (item.event.type === 'failed') { flushLiveText(); activeRun = { ...activeRun!, status: 'failed', last_sequence: cursor }; pageError = item.event.message; }
          else if (item.event.type === 'interrupted') { flushLiveText(); activeRun = { ...activeRun!, status: 'interrupted', last_sequence: cursor }; }
          else if (item.event.type === 'usage') { usage = { input: item.event.input_tokens, output: item.event.output_tokens }; activeRun = { ...activeRun!, last_sequence: cursor }; }
          else if (item.event.type === 'tool_activity') { toolActivity = item.event.label; activeRun = { ...activeRun!, last_sequence: cursor }; }
          else if (item.event.type === 'tool_calls_ready') { activeRun = { ...activeRun!, last_sequence: cursor }; }
          else {
            if (item.event.type === 'text_delta') bufferedText += item.event.text;
            if (item.event.type === 'reasoning_delta') bufferedReasoning += item.event.text;
            if (messageListElement) autoFollowOutput = messageListElement.scrollHeight - messageListElement.scrollTop - messageListElement.clientHeight < 80;
            if (!renderScheduled) {
              renderScheduled = true;
              requestAnimationFrame(flushLiveText);
            }
            activeRun = { ...activeRun!, last_sequence: cursor };
          }
        });
        if (!received) await new Promise(resolve => setTimeout(resolve, 250));
      } catch (cause) {
        if (controller.signal.aborted) return;
        attempts += 1;
        if (attempts > 8) { pageError = message(cause); return; }
        await new Promise(resolve => setTimeout(resolve, 400));
      } finally {
        if (monitorControllers.get(run.id) === controller) monitorControllers.delete(run.id);
      }
    }
    if (selectedConversationId === run.conversation_id) {
      conversationDetail = await fetchConversation(run.conversation_id);
      await tick();
      scrollToLatest();
      await loadConversationList();
    }
  }

  function flushLiveText() {
    const shouldFollow = autoFollowOutput;
    if (bufferedText) { liveText += bufferedText; bufferedText = ''; }
    if (bufferedReasoning) { liveReasoning += bufferedReasoning; bufferedReasoning = ''; }
    renderScheduled = false;
    if (shouldFollow) void tick().then(scrollToLatest);
    autoFollowOutput = true;
  }

  function scrollToLatest() {
    if (messageListElement) messageListElement.scrollTop = messageListElement.scrollHeight;
  }

  async function stopGeneration() {
    if (!activeRun) return;
    stopping = true;
    try { activeRun = await cancelRun(activeRun.id); }
    catch (cause) { pageError = message(cause); }
    finally { stopping = false; }
  }

  function messageContent(contentJson: string) {
    try {
      const parts = JSON.parse(contentJson) as Array<{ text?: string }>;
      return parts.map(part => part.text ?? '').join('');
    } catch { return ''; }
  }

  function messageAttachments(contentJson: string): Array<{ attachment_id: string; name?: string; media_type?: string }> {
    try { return (JSON.parse(contentJson) as Array<{ type?: string; attachment_id?: string; name?: string; media_type?: string }>).filter(part => part.type === 'attachment' && part.attachment_id).map(part => ({ attachment_id: part.attachment_id!, name: part.name, media_type: part.media_type })); }
    catch { return []; }
  }

  function composerKey(event: KeyboardEvent) {
    const runActive = activeRun && !['completed', 'cancelled', 'failed', 'interrupted'].includes(activeRun.status);
    if (event.key === 'Enter' && !event.shiftKey && !event.isComposing && !runActive) {
      event.preventDefault();
      (event.currentTarget as HTMLTextAreaElement).form?.requestSubmit();
    }
  }

  function renderMarkdown(source: string) {
    const linked = source.replace(/\[source:([A-Za-z0-9_-]{1,128})\]/g, (token, id: string) => webEvidence.some(item => item.id === id) ? `[Source ${id}](${webEvidence.find(item => item.id === id)!.url})` : token);
    return DOMPurify.sanitize(markdown.render(linked), { USE_PROFILES: { html: true, mathMl: true } });
  }

  async function copyCode(event: MouseEvent) {
    const button = (event.target as HTMLElement).closest<HTMLButtonElement>('button[data-copy-code]');
    if (!button) return;
    const code = button.parentElement?.querySelector('pre code')?.textContent ?? '';
    await copyMessage(code);
  }

  async function copyMessage(value: string) {
    try { await navigator.clipboard.writeText(value); notice = 'Message copied.'; }
    catch { notice = 'Clipboard access is unavailable in this browser.'; }
  }

  async function submitConnection(event: SubmitEvent) {
    event.preventDefault();
    saving = true;
    notice = '';
    try {
      if (form.api_key.trim() && !window.isSecureContext) {
        throw new Error('Use localhost or HTTPS before entering an API key. This page is using an unencrypted connection.');
      }
      const input: ConnectionInput = {
        name: form.name.trim(),
        base_url: form.base_url.trim(),
        ...(form.models_url.trim() ? { models_url: form.models_url.trim() } : {}),
        ...(editingId && !form.models_url.trim() ? { clear_models_url: true } : {}),
        ...(form.api_key_env.trim() ? { api_key_env: form.api_key_env.trim() } : {}),
        ...(form.api_key.trim() ? { api_key: form.api_key.trim() } : {}),
        ...(form.clear_credentials ? { clear_credentials: true } : {}),
        send_opencode_session: form.send_opencode_session
      };
      const saved = await saveConnection(input, editingId || undefined);
      await loadConnections();
      notice = `${saved.name} saved.`;
      form = { name: '', base_url: 'http://127.0.0.1:11434/v1', models_url: '', api_key_env: '', api_key: '', clear_credentials: false, send_opencode_session: false };
      editingId = '';
      editingHasCredentials = false;
    } catch (cause) {
      notice = message(cause);
    } finally {
      saving = false;
    }
  }

  function editConnection(connection: Connection) {
    editingId = connection.id;
    editingHasCredentials = connection.authentication_configured;
    form = { name: connection.name, base_url: connection.base_url, models_url: connection.models_url ?? '', api_key_env: '', api_key: '', clear_credentials: false, send_opencode_session: connection.send_opencode_session };
    notice = 'Saved credentials are write-only. Leave blank to keep them, enter a replacement, or remove them below.';
    window.scrollTo({ top: 0, behavior: 'smooth' });
  }

  async function removeConnection(connection: Connection) {
    try {
      await deleteConnection(connection.id);
      connections = connections.filter(item => item.id !== connection.id);
      delete modelsByConnection[connection.id];
      localStorage.removeItem(`eggui.models.${connection.id}`);
      notice = `${connection.name} removed.`;
    } catch (cause) {
      notice = message(cause);
    }
  }

  async function testConnection(connection: Connection) {
    checkingId = connection.id;
    notice = '';
    try {
      const result = await checkConnection(connection.id);
      modelsByConnection[connection.id] = await fetchModels(connection.id);
      notice = `Connected. ${result.model_count} model${result.model_count === 1 ? '' : 's'} found.`;
    } catch (cause) {
      notice = message(cause);
    } finally {
      checkingId = '';
    }
  }

  function chooseDefault(connection: Connection, model: Model) {
    defaultModel = `${connection.id}:${model.id}`;
    localStorage.setItem('eggui.defaultModel', defaultModel);
    notice = `${model.id} is your default model.`;
  }

  function toggleFavorite(connection: Connection, model: Model) {
    const key = `${connection.id}:${model.id}`;
    favoriteModels = favoriteModels.includes(key) ? favoriteModels.filter(item => item !== key) : [...favoriteModels, key];
    localStorage.setItem('eggui.favoriteModels', JSON.stringify(favoriteModels));
  }

  function message(cause: unknown) {
    return cause instanceof Error ? cause.message : 'The request could not be completed.';
  }
</script>

<svelte:head>
  <meta name="description" content="Connect a local or remote OpenAI-compatible model" />
</svelte:head>

<main>
  <header class="topbar">
    <a href="/" class="brand" aria-label="EggUI home"><span class="mark">e</span><span>EGGUI</span></a>
    <nav class="main-nav" aria-label="Main navigation">
      <button class:current={view === 'chat'} type="button" onclick={() => view = 'chat'}>Chat</button>
      <button class:current={view === 'connections'} type="button" onclick={() => view = 'connections'}>Connections</button>
    </nav>
    <span class="privacy"><span class:ready={online} class="dot"></span>{online ? 'LOCAL SERVER CONNECTED' : 'CONNECTING TO LOCAL SERVER'}</span>
  </header>

  {#if view === 'chat'}
    <section class="chat-workspace" aria-label="Chat workspace">
      <aside class="chat-sidebar">
        <div class="sidebar-heading"><p class="eyebrow">YOUR HISTORY</p><button class="primary" type="button" onclick={newConversation} disabled={!online}>New chat</button></div>
        {#if conversations.length === 0}
          <div class="empty chat-empty"><span class="empty-mark">✳</span><p>No conversations yet.</p><span>Create a chat to begin.</span></div>
        {:else}
          <div class="conversation-list" aria-label="Conversations">
            {#each conversations as item (item.id)}
              <button data-conversation-id={item.id} class:chosen={selectedConversationId === item.id} type="button" onclick={() => selectConversation(item.id)}>{#if item.pinned}★ {/if}{item.title}{#if item.folder_name}<small> · {item.folder_name}</small>{/if}</button>
            {/each}
            </div>
        {/if}
        <details class="sidebar-more">
          <summary>Organize and export</summary>
          <label class="archived-toggle"><input type="checkbox" bind:checked={showArchived} onchange={loadConversationList} /> Show archived</label>
          <form class="history-search" onsubmit={searchHistory}><label for="history-query">Search chats</label><div><input id="history-query" bind:value={searchQuery} placeholder="Search local messages" /><button class="quiet" type="submit">Find</button></div></form>
          <button class="quiet rebuild-search" type="button" onclick={repairSearchIndex}>Rebuild search index</button>
          {#if searchError}<p class="error" role="alert">{searchError}</p>{/if}
          {#if searchResults.length}<div class="search-results" aria-label="Search results"><p class="eyebrow">RESULTS</p>{#each searchResults as result (result.message_id)}<button type="button" onclick={() => openSearchResult(result)}><strong>{result.conversation_title}</strong><small>{result.branch_name} · {result.role}</small><span>{result.snippet}</span></button>{/each}{#if searchHasMore}<button class="quiet" type="button" onclick={moreSearchResults}>More results</button>{/if}</div>{/if}
          <form class="new-folder" onsubmit={makeFolder}><label for="folder-name">New folder</label><div><input id="folder-name" bind:value={folderNameDraft} maxlength="80" placeholder="Folder name" required /><button class="quiet" type="submit">Add</button></div></form>
          <div class="portability"><button class="quiet" type="button" onclick={downloadExport}>Export JSON</button><form onsubmit={preflightImport}><label for="import-file">Import JSON</label><input id="import-file" type="file" accept="application/json,.json" onchange={selectImportFile} /><label for="import-mode">Import mode</label><select id="import-mode" bind:value={importMode}><option value="merge">Merge, keep existing</option><option value="replace">Replace local conversations</option></select><button class="quiet" type="submit" disabled={!importFile}>Validate import</button></form>{#if importPreview}<p role="status">{importPreview}</p>{#if importBundleDraft}<button class="quiet" type="button" onclick={applyImport}>{importMode === 'replace' ? 'Apply replace import' : 'Apply merge import'}</button>{/if}{/if}</div>
        </details>
      </aside>
      <section class="chat-panel" aria-label="Conversation">
        {#if !selectedConversationId}
          <div class="chat-welcome">{#if connections.length === 0}<h1>Start a chat</h1><p>Add a model connection before sending a message.</p><button class="primary" type="button" onclick={() => view = 'connections'}>Open connections</button>{:else}<h1>Start a chat</h1><p>Open a chat, then choose a connection and model in the composer.</p><button class="primary" type="button" onclick={newConversation}>New chat</button>{/if}</div>
        {:else}
          <div class="chat-title"><div><p class="eyebrow">CONVERSATION</p>{#if editingTitle}<form class="title-form" onsubmit={saveTitle}><input bind:value={titleDraft} maxlength="160" aria-label="Conversation title" required /><button class="quiet" type="submit">Save title</button><button class="quiet" type="button" onclick={() => editingTitle = false}>Cancel</button></form>{:else}<div class="title-line"><h2>{conversationDetail?.conversation.title ?? 'Loading…'}</h2><button class="quiet" type="button" onclick={() => { titleDraft = conversationDetail?.conversation.title ?? ''; editingTitle = true; }}>Rename</button><button class="quiet" type="button" onclick={togglePinned}>{conversationDetail?.conversation.pinned ? 'Unpin' : 'Pin'}</button><button class="quiet" type="button" onclick={toggleArchived}>{conversationDetail?.conversation.archived ? 'Unarchive' : 'Archive'}</button><label class="branch-picker">Folder <select aria-label="Conversation folder" value={conversationDetail?.conversation.folder_id ?? ''} onchange={moveToFolder}><option value="">None</option>{#each folders as folder (folder.id)}<option value={folder.id}>{folder.name}</option>{/each}</select></label>{#if (conversationDetail?.branches.length ?? 0) > 1}<label class="branch-picker">Version <select aria-label="Conversation version" value={conversationDetail?.conversation.selected_branch_id} onchange={changeBranch}>{#each conversationDetail?.branches ?? [] as branch (branch.id)}<option value={branch.id}>{branch.name}</option>{/each}</select></label>{/if}</div>{/if}</div><span class="count">{conversationDetail?.messages.length.toString().padStart(2, '0') ?? '··'}</span></div>
          <details class="instructions-disclosure" bind:open={instructionsOpen}>
            <summary>Instructions</summary>
            <form class="instructions-form" onsubmit={saveInstructions}>
              <label for="instructions-body">Conversation instructions</label>
              <p class="field-hint">Optional tone and task guidance. Stored per conversation, max 8000 characters, sent as its own system line (not merged with web sources).</p>
              <textarea id="instructions-body" bind:value={instructionsDraft} maxlength="8000" rows="4" placeholder="Optional tone and task guidance…"></textarea>
              <button class="quiet" type="submit" disabled={instructionsSaving || !online}>{instructionsSaving ? 'Saving…' : 'Save instructions'}</button>
            </form>
            <label class="model-web-search">
              <input type="checkbox" checked={Boolean(conversationDetail?.conversation.model_web_search)} disabled={!eggsearchEnabled} onchange={(event) => void toggleModelWebSearch((event.currentTarget as HTMLInputElement).checked)} />
              Let the model search the web
            </label>
            {#if !eggsearchEnabled}<p class="field-hint">Web search is not configured. Set EGGUI_EGGSEARCH_URL on the server to enable the model-invoked search option.</p>{/if}
          </details>
          {#if eggsearchEnabled}<div class="web-strip"><form class="web-search-form" onsubmit={runWebSearch}><label for="web-search-query">Search web for this conversation</label><div><input id="web-search-query" bind:value={webSearchQuery} maxlength="512" placeholder="Search external sources only when you ask" /><button class="quiet" type="submit" disabled={webSearchBusy || !webSearchQuery.trim()}>{webSearchBusy ? 'Searching…' : 'Search web'}</button></div></form>
          {#if webWarnings.length}<p class="field-hint">{webWarnings.join(' · ')}</p>{/if}
          {#if webEvidence.length}<section class="web-evidence" aria-label="Web sources"><p class="eyebrow">EXTERNAL SOURCES · UNTRUSTED</p>{#each webEvidence as source (source.id)}<article class="source-card"><div><a href={source.url} target="_blank" rel="noopener noreferrer">{source.title}</a><small>{source.url}</small><p>{source.snippet}</p>{#if source.content_snapshot}<details><summary>Fetched source excerpt</summary><pre>{source.content_snapshot}</pre><small>Snapshot SHA-256 · {source.snapshot_sha256}</small></details>{/if}</div><div class="source-actions">{#if !source.content_snapshot}<button class="quiet" type="button" onclick={() => fetchWebSource(source.id)} disabled={webSearchBusy}>Fetch</button>{/if}<label><input type="checkbox" checked={selectedEvidenceIds.includes(source.id)} onchange={() => toggleEvidence(source.id)} /> Include</label></div></article>{/each}</section>{/if}</div>{/if}
          <div class="message-list" bind:this={messageListElement}>
            {#each conversationDetail?.messages ?? [] as item (item.id)}
              <article id="message-{item.id}" class:assistant-message={item.role === 'assistant'} class="message-card"><div class="message-meta"><span class="message-role">{item.role === 'assistant' ? 'EGGUI' : 'YOU'}</span>{#if item.role === 'assistant'}<button class="copy-button" type="button" onclick={() => copyMessage(messageContent(item.content_json))}>Copy</button><button class="copy-button" type="button" onclick={() => regenerate(item.id)}>Regenerate</button>{:else if item.role === 'user'}<button class="copy-button" type="button" onclick={() => editPrompt(item.id, messageContent(item.content_json))}>Edit</button>{/if}</div><div class="markdown">{@html renderMarkdown(messageContent(item.content_json))}</div>{#each messageAttachments(item.content_json) as attachment (attachment.attachment_id)}<a class="attachment-card" href="/api/v1/attachments/{encodeURIComponent(attachment.attachment_id)}">{#if attachment.media_type?.startsWith('image/')}<img src="/api/v1/attachments/{encodeURIComponent(attachment.attachment_id)}" alt={attachment.name ?? 'Attached image'} />{:else}<span>▤ {attachment.name ?? 'Attached file'} · Download</span>{/if}</a>{/each}</article>
            {/each}
            {#if activeRun && !['completed', 'cancelled', 'failed', 'interrupted'].includes(activeRun.status)}
              <article class="message-card assistant-message"><span class="message-role">EGGUI · GENERATING</span>{#if toolActivity}<p class="tool-activity" role="status">{toolActivity}</p>{/if}{#if liveReasoning}<details class="reasoning"><summary>Reasoning</summary><p>{liveReasoning}</p></details>{/if}<p>{liveText || 'Waiting for the first response…'}</p></article>
            {/if}
            {#if activeRun?.status === 'completed' && liveReasoning}<article class="message-card assistant-message"><details class="reasoning"><summary>Provider reasoning</summary><p>{liveReasoning}</p></details></article>{/if}
            {#if activeRun && activeRun.status !== 'completed' && ['cancelled', 'failed', 'interrupted'].includes(activeRun.status) && liveText}
              <article class="message-card assistant-message"><span class="message-role">EGGUI · {activeRun.status.toUpperCase()} · PARTIAL RESPONSE</span><p>{liveText}</p></article>
            {/if}
          </div>
          <p class="context-note">Selected branch context · {(contextBytes / 1024).toFixed(1)} KiB / 900 KiB{#if contextBytes > 900 * 1024}<span role="alert"> · Over limit; shorten or edit this branch before generating.</span>{/if}</p>
          {#if usage.input !== null || usage.output !== null}<p class="usage-note">Provider usage · {usage.input ?? '—'} input / {usage.output ?? '—'} output tokens</p>{/if}
          {#if notice}<p class="notice chat-notice" role="status">{notice}</p>{/if}
          {#if pageError}<p class="error chat-error" role="alert">{pageError}</p>{/if}
          <form class="composer" onsubmit={sendMessage}>
            {#if editingMessageId}<div class="edit-indicator" role="status">Editing a previous prompt <button type="button" class="quiet" onclick={() => { editingMessageId = ''; messageDraft = ''; }}>Cancel edit</button></div>{/if}
            <div class="model-picker">
              <label>Connection
                <select bind:value={selectedConnectionId} onchange={() => { selectedModelId = ''; void loadModels(); }}>
                  <option value="">Choose connection</option>
                  {#each connections as connection (connection.id)}<option value={connection.id}>{connection.name}</option>{/each}
                </select>
              </label>
              <label>Model
                <select bind:value={selectedModelId} disabled={!selectedConnectionId || !modelsByConnection[selectedConnectionId]?.length}>
                  <option value="">{checkingId === selectedConnectionId ? 'Loading models…' : 'Choose model'}</option>
                  {#each modelsByConnection[selectedConnectionId] ?? [] as model (model.id)}<option value={model.id}>{model.id}</option>{/each}
                </select>
                <input bind:value={selectedModelId} maxlength="512" placeholder="Or enter a model ID manually" aria-label="Manual model ID" />
              </label>
              {#if selectedConnectionId && !modelsByConnection[selectedConnectionId]}<button class="quiet" type="button" onclick={loadModels} disabled={checkingId === selectedConnectionId}>Discover models</button>{/if}
            </div>
            {#if selectedModelId && !modelsByConnection[selectedConnectionId]?.some(model => model.id === selectedModelId)}<p class="field-hint model-warning">Manual model ID: the provider may reject unsupported names.</p>{/if}
            <label class="composer-label" for="message-draft">Message</label>
            <label class="attachment-picker" ondragover={(event) => event.preventDefault()} ondrop={dropAttachments}>Attach images or files · drop here <input aria-label="Attach files" type="file" multiple accept="image/png,image/jpeg,image/gif,image/webp,application/pdf,text/plain,application/octet-stream" onchange={addAttachments} disabled={!online || Boolean(editingMessageId) || pendingAttachments.length >= 8} /></label>
            {#each Object.entries(uploadProgress) as [name, percent] (name)}<p class="upload-progress" role="status">Uploading {name} · {percent}%</p>{/each}
            {#if pendingAttachments.length}<ul class="pending-attachments" aria-label="Pending attachments">{#each pendingAttachments as attachment (attachment.id)}<li><span>{attachment.name} · {(attachment.bytes / 1024).toFixed(0)} KiB</span><button class="quiet" type="button" onclick={() => removePendingAttachment(attachment.id)}>Remove</button></li>{/each}</ul>{/if}
            <textarea id="message-draft" bind:value={messageDraft} oninput={saveDraft} onkeydown={composerKey} rows="3" maxlength="1000000" placeholder="Ask anything… (Enter to send, Shift+Enter for a new line)" disabled={!online}></textarea>
            <div class="composer-footer"><span>Provider keys stay on this device.</span>{#if activeRun && !['completed', 'cancelled', 'failed', 'interrupted'].includes(activeRun.status)}<button class="quiet danger" type="button" onclick={stopGeneration} disabled={stopping}>{stopping ? 'Stopping…' : 'Stop response'}</button>{:else}<div class="composer-actions">{#if activeRun?.status === 'failed'}<button class="quiet" type="button" onclick={retryLastRun} disabled={!online}>Retry failed response</button>{/if}<button class="primary" type="submit" disabled={!messageDraft.trim() || !selectedModelId || !online}>{editingMessageId ? 'Save edit and generate' : 'Send message'}</button></div>{/if}</div>
          </form>
          <p class="sr-only" role="status" aria-live="polite">{activeRun && !['completed', 'cancelled', 'failed', 'interrupted'].includes(activeRun.status) ? 'A response is generating.' : activeRun?.status === 'completed' ? 'Response complete.' : activeRun?.status === 'failed' ? 'Response failed.' : activeRun?.status === 'cancelled' ? 'Response stopped.' : ''}</p>
        {/if}
      </section>
    </section>
  {:else}
  <div class="layout">
    <section class="intro" aria-labelledby="title">
      <p class="eyebrow">YOUR LOCAL WORKSPACE</p>
      <h1 id="title">Bring your<br />model home.</h1>
      <p class="lede">Connect a local or OpenAI-compatible model. Your provider key stays on the server and never enters browser storage.</p>
      <div class="status" role="status">
        <span class:ready={online} class="dot"></span>{online ? `${connections.length} connection${connections.length === 1 ? '' : 's'} configured` : pageError || 'Starting EggUI…'}
      </div>
      <p class="small-note">Cleartext HTTP is accepted only for loopback model endpoints. Remote providers must use HTTPS.</p>
    </section>

    <section class="panel" aria-labelledby="connections-title">
      <div class="section-heading">
        <div><p class="eyebrow">PROVIDER SETTINGS</p><h2 id="connections-title">Connections</h2></div>
        <span class="count">{connections.length.toString().padStart(2, '0')}</span>
      </div>

      <form onsubmit={submitConnection} class="connection-form">
        <label>Connection name
          <input bind:value={form.name} maxlength="80" autocomplete="organization" placeholder="Local model" required />
        </label>
        <label>API base URL
          <input bind:value={form.base_url} type="url" maxlength="2048" spellcheck="false" placeholder="http://127.0.0.1:11434/v1" required />
          <span class="field-hint">Use the provider’s OpenAI-compatible API base URL.</span>
        </label>
        <label>Model discovery URL <span class="optional">OPTIONAL</span>
          <input bind:value={form.models_url} type="url" maxlength="2048" spellcheck="false" placeholder="https://api.example/v1/models" />
          <span class="field-hint">Use this when the provider lists models at a different URL than the API base URL plus <code>/models</code>. Chat still uses the API base URL.</span>
        </label>
        <label>API key <span class="optional">OPTIONAL</span>
          <input bind:value={form.api_key} type="password" maxlength="4096" spellcheck="false" autocomplete="new-password" placeholder={editingId ? 'Leave blank to keep the saved key' : 'Paste provider API key'} oninput={() => { form.clear_credentials = false; }} />
          <span class="field-hint">Saved in private server settings and never returned to the page. Enter keys only on localhost or over HTTPS.</span>
        </label>
        <label>API key environment variable <span class="optional">OPTIONAL</span>
          <input bind:value={form.api_key_env} maxlength="128" spellcheck="false" autocomplete="off" placeholder="OPENAI_API_KEY" oninput={() => { form.clear_credentials = false; }} />
          <span class="field-hint">Alternative to saving the key here. Set the variable before starting EggUI. Choose one credential source.</span>
        </label>
        <label class="credential-clear"><input type="checkbox" bind:checked={form.send_opencode_session} /> Send an OpenCode session id with chat requests</label>
        <span class="field-hint">Uses this conversation's id as <code>x-opencode-session</code>. Turn this on for OpenCode Go. Model discovery does not send it, and it is not an API key.</span>
        {#if editingId && editingHasCredentials}
          <label class="credential-clear"><input type="checkbox" bind:checked={form.clear_credentials} /> Remove the saved key or environment reference</label>
        {/if}
        <div class="form-actions">
          <button class="primary" type="submit" disabled={saving || !online}>{saving ? 'Saving…' : editingId ? 'Save changes' : 'Add connection'}</button>
          {#if editingId}<button class="quiet" type="button" onclick={() => { editingId = ''; editingHasCredentials = false; form = { name: '', base_url: 'http://127.0.0.1:11434/v1', models_url: '', api_key_env: '', api_key: '', clear_credentials: false, send_opencode_session: false }; }}>Cancel</button>{/if}
        </div>
      </form>

      {#if notice}<p class="notice" role="status">{notice}</p>{/if}
      {#if pageError}<p class="error" role="alert">{pageError}</p>{/if}

      <div class="connection-list" aria-live="polite">
        {#if connections.length === 0}
          <div class="empty"><span class="empty-mark">↗</span><p>No connections yet.</p><span>Add a provider to discover its models.</span></div>
        {:else}
          {#each connections as connection (connection.id)}
            <article class="connection-card">
              <div class="connection-head">
                <div><h3>{connection.name}</h3><p class="endpoint">{connection.base_url}</p></div>
                <span class="auth-state">{connection.authentication_configured ? 'KEY SET' : 'NO KEY'}</span>
              </div>
              <div class="connection-actions">
                <button class="quiet" type="button" onclick={() => testConnection(connection)} disabled={checkingId === connection.id}>{checkingId === connection.id ? 'Checking…' : 'Test & discover'}</button>
                <button class="quiet" type="button" onclick={() => editConnection(connection)}>Edit</button>
                <button class="quiet danger" type="button" onclick={() => removeConnection(connection)}>Remove</button>
              </div>
              {#if modelsByConnection[connection.id]}
                <ul class="models" aria-label={`Models from ${connection.name}`}>
                  {#each modelsByConnection[connection.id] as model (model.id)}
                    <li><span><strong>{model.id}</strong>{#if model.owned_by}<small>{model.owned_by}</small>{/if}</span><div class="model-actions"><button class="favorite-button" type="button" aria-label={`${favoriteModels.includes(`${connection.id}:${model.id}`) ? 'Remove' : 'Add'} ${model.id} ${favoriteModels.includes(`${connection.id}:${model.id}`) ? 'from' : 'to'} favorites`} aria-pressed={favoriteModels.includes(`${connection.id}:${model.id}`)} onclick={() => toggleFavorite(connection, model)}>{favoriteModels.includes(`${connection.id}:${model.id}`) ? '★' : '☆'}</button><button class="default-button" type="button" aria-pressed={defaultModel === `${connection.id}:${model.id}`} onclick={() => chooseDefault(connection, model)}>{defaultModel === `${connection.id}:${model.id}` ? 'DEFAULT' : 'Set default'}</button></div></li>
                  {/each}
                  {#if modelsByConnection[connection.id].length === 0}<li class="empty-models">Provider returned no models.</li>{/if}
                </ul>
              {/if}
            </article>
          {/each}
        {/if}
      </div>
      <p class="footer-note">Model discovery runs only when you request it. EggUI does not require Eggpool or send telemetry.</p>
    </section>
  </div>
  {/if}
  <footer><span>EGGUI · LOCAL FIRST</span><span>PROVIDER SETTINGS</span></footer>
</main>
