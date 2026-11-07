import { tick } from 'svelte';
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
  branchMessage,
  generateFromMessage,
  regenerateMessage,
  selectBranch,
  cancelRun,
  deleteConnection,
  deleteConversation,
  health,
  latestRun,
  models as fetchModels,
  saveConnection,
  uploadAttachment,
  deleteAttachment,
  eggsearchStatus,
  appSettings,
  updateAppSettings,
  searchWeb,
  conversationEvidence,
  fetchEvidence,
  patchConversation,
  retryRun as createRetryRun,
  startRun,
  streamRunEvents,
  type Conversation,
  type ConversationDetail,
  type EggsearchStatus,
  type AppSettings,
  type Connection,
  type Model,
  type SearchResult,
  type Folder,
  type PortableBundle,
  type Attachment,
  type WebEvidence,
  type Run
} from './api';
import { toasts } from './toasts.svelte';
import { confirmDialog } from './confirm.svelte';
import { router, type Route } from './router.svelte';
import { theme } from './theme.svelte';
import { renderMarkdown } from './markdown';
import { groupConversations, type ConversationGroup } from './format';
import { splitDeepResearchMention } from './tools';

type ConnectionForm = {
  name: string;
  base_url: string;
  models_url: string;
  api_key_env: string;
  api_key: string;
  clear_credentials: boolean;
  send_opencode_session: boolean;
};

type ProviderPreset = 'ollama' | 'lmstudio' | 'opencode' | 'custom';

const terminalStatuses = ['completed', 'cancelled', 'failed', 'interrupted'];
const emptyConnectionForm = (): ConnectionForm => ({
  name: '',
  base_url: 'http://127.0.0.1:11434/v1',
  models_url: '',
  api_key_env: '',
  api_key: '',
  clear_credentials: false,
  send_opencode_session: false
});

export class AppState {
  online = $state(false);
  booting = $state(true);
  bootError = $state('');

  connections = $state<Connection[]>([]);
  modelsByConnection = $state<Record<string, Model[]>>({});
  checkingId = $state('');
  defaultModel = $state('');
  favoriteModels = $state<string[]>([]);

  conversations = $state<Conversation[]>([]);
  folders = $state<Folder[]>([]);
  selectedFolderId = $state<string | null>(null);
  showArchived = $state(false);

  selectedConversationId = $state('');
  conversationDetail = $state<ConversationDetail | null>(null);
  loadingConversationId = $state('');
  selectedConnectionId = $state('');
  selectedModelId = $state('');
  messageDraft = $state('');
  activeRun = $state<Run | null>(null);
  liveText = $state('');
  liveReasoning = $state('');
  usage = $state<{ input: number | null; output: number | null }>({ input: null, output: null });
  runError = $state('');
  toolActivity = $state('');
  stopping = $state(false);

  editingTitle = $state(false);
  titleDraft = $state('');
  editingMessageId = $state('');

  pendingAttachments = $state<Attachment[]>([]);
  uploadProgress = $state<Record<string, number>>({});

  eggsearchEnabled = $state(false);
  eggsearchBusy = $state(false);
  eggsearchConfigured = $state(false);
  webSearchEnabled = $state(true);
  webSearchSettingBusy = $state(false);
  eggsearchMessage = $state('');
  eggsearchTools = $state<string[]>([]);
  eggsearchEndpoint = $state('');
  eggsearchVersion = $state('');
  webSearchQuery = $state('');
  webSearchBusy = $state(false);
  webEvidence = $state<WebEvidence[]>([]);
  selectedEvidenceIds = $state<string[]>([]);
  webWarnings = $state<string[]>([]);

  instructionsDraft = $state('');
  instructionsSaving = $state(false);
  contextPanel = $state<'instructions' | 'sources' | 'details' | null>(null);

  searchQuery = $state('');
  searchResults = $state<SearchResult[]>([]);
  searchOffset = $state(0);
  searchHasMore = $state(false);
  searchError = $state('');
  searchDialogOpen = $state(false);

  folderNameDraft = $state('');
  importFile = $state<File | null>(null);
  importBundleDraft = $state<PortableBundle | null>(null);
  importMode = $state<'merge' | 'replace'>('merge');
  importPreview = $state('');
  importing = $state(false);

  sidebarOpen = $state(false);
  commandOpen = $state(false);
  connectionEditorOpen = $state(false);
  connectionEditorId = $state('');
  connectionHasCredentials = $state(false);
  connectionError = $state('');
  connectionForm = $state<ConnectionForm>(emptyConnectionForm());

  messageListElement = $state<HTMLDivElement | undefined>(undefined);
  autoFollowOutput = true;
  showJumpToLatest = $state(false);

  private bufferedText = '';
  private bufferedReasoning = '';
  private renderScheduled = false;
  private draftSaveTimer: ReturnType<typeof setTimeout> | undefined;
  private monitorControllers = new Map<string, AbortController>();
  private started = false;
  private focusReturn: HTMLElement | null = null;

  get isGenerating(): boolean {
    return Boolean(this.activeRun && !terminalStatuses.includes(this.activeRun.status));
  }

  get selectedConnection(): Connection | undefined {
    return this.connections.find(item => item.id === this.selectedConnectionId);
  }

  get selectedModel(): string {
    return this.selectedModelId;
  }

  get activeModels(): Model[] {
    return this.modelsByConnection[this.selectedConnectionId] ?? [];
  }

  get contextBytes(): number {
    const messages = (this.conversationDetail?.messages ?? [])
      .filter(item => item.role === 'user' || item.role === 'assistant')
      .map(item => ({ role: item.role, content: this.messageContent(item.content_json) }));
    return new TextEncoder().encode(JSON.stringify(messages)).length;
  }

  get contextLimitBytes(): number {
    return 900 * 1024;
  }

  get contextTokens(): number {
    return Math.ceil(this.contextBytes / 4);
  }

  get contextTokenLimit(): number {
    return Math.ceil(this.contextLimitBytes / 4);
  }

  get contextPercent(): number {
    return Math.min(100, Math.round((this.contextBytes / this.contextLimitBytes) * 100));
  }

  get canSend(): boolean {
    return this.online
      && Boolean(this.selectedConnectionId)
      && Boolean(this.selectedModelId)
      && Boolean(splitDeepResearchMention(this.messageDraft).content.trim())
      && !this.isGenerating;
  }

  get activeConversations(): Conversation[] {
    return this.conversations.filter(item =>
      !item.archived && (!this.selectedFolderId || item.folder_id === this.selectedFolderId)
    );
  }

  get pinnedConversations(): Conversation[] {
    return this.activeConversations.filter(item => item.pinned);
  }

  get recentGroups(): ConversationGroup[] {
    return groupConversations(this.activeConversations);
  }

  get archivedConversations(): Conversation[] {
    return this.conversations.filter(item => item.archived);
  }

  get currentConversation(): Conversation | null {
    return this.conversationDetail?.conversation ?? null;
  }

  get modelDisplay(): string {
    return this.selectedModelId || 'Choose model';
  }

  async start() {
    if (this.started) return;
    this.started = true;
    theme.init();
    router.init();
    document.addEventListener('click', this.onDocumentClick);
    document.addEventListener('keydown', this.onGlobalKeydown);
    this.defaultModel = this.readStorage('eggui.defaultModel') ?? '';
    try {
      const storedFavorites = this.readStorage('eggui.favoriteModels');
      this.favoriteModels = storedFavorites ? JSON.parse(storedFavorites) as string[] : [];
    } catch {
      this.favoriteModels = [];
    }
    try {
      await health();
      this.online = true;
      await Promise.all([
        this.loadConnections(),
        this.loadConversationList(),
        this.loadFolders(),
        eggsearchStatus().then(status => this.applyEggsearchStatus(status)).catch(() => {
          this.eggsearchEnabled = false;
          this.eggsearchConfigured = false;
          this.eggsearchMessage = 'Web search status could not be checked.';
        }),
        appSettings().then(settings => this.applyAppSettings(settings)).catch(() => {})
      ]);
    } catch (cause) {
      this.bootError = this.message(cause);
    } finally {
      this.booting = false;
    }
  }

  applyAppSettings(settings: AppSettings) {
    this.webSearchEnabled = settings.web_search_enabled;
  }

  async setWebSearchEnabled(event: Event) {
    const enabled = (event.currentTarget as HTMLInputElement).checked;
    this.webSearchSettingBusy = true;
    try {
      this.applyAppSettings(await updateAppSettings({ web_search_enabled: enabled }));
      toasts.success(enabled ? 'Web search enabled for chats.' : 'Web search disabled for chats.');
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.webSearchSettingBusy = false;
    }
  }

  applyEggsearchStatus(status: EggsearchStatus) {
    this.eggsearchEnabled = status.enabled;
    this.eggsearchConfigured = status.configured;
    this.eggsearchMessage = status.message || (status.enabled ? 'Web search is ready.' : 'Web search is unavailable.');
    this.eggsearchTools = status.tools ?? [];
    this.eggsearchEndpoint = status.endpoint ?? '';
    this.eggsearchVersion = status.server_version ?? '';
  }

  async refreshEggsearchStatus() {
    if (this.eggsearchBusy) return;
    this.eggsearchBusy = true;
    try {
      this.applyEggsearchStatus(await eggsearchStatus());
    } catch (cause) {
      this.eggsearchEnabled = false;
      this.eggsearchTools = [];
      this.eggsearchMessage = this.message(cause);
    } finally {
      this.eggsearchBusy = false;
    }
  }

  dispose() {
    document.removeEventListener('click', this.onDocumentClick);
    document.removeEventListener('keydown', this.onGlobalKeydown);
    theme.dispose();
    router.dispose();
    for (const controller of this.monitorControllers.values()) controller.abort();
    this.monitorControllers.clear();
  }

  async onRouteChange(route: Route) {
    this.sidebarOpen = false;
    if (route.name === 'connections') {
      document.title = 'Connections · EggUI';
      return;
    }
    if (route.name === 'settings') {
      document.title = 'Settings · EggUI';
      return;
    }
    document.title = this.currentConversation?.title ? `${this.currentConversation.title} · EggUI` : 'EggUI';
    if (!route.conversationId) {
      if (this.selectedConversationId) this.clearConversation();
      return;
    }
    if (route.conversationId === this.selectedConversationId && this.conversationDetail) return;
    await this.selectConversation(route.conversationId);
  }

  async loadConnections() {
    try {
      this.connections = await fetchConnections();
      this.applySavedDefault();
      for (const connection of this.connections) {
        const cached = this.readStorage(`eggui.models.${connection.id}`);
        if (!cached) continue;
        try { this.modelsByConnection[connection.id] = JSON.parse(cached) as Model[]; }
        catch { /* A stale local catalog is ignored. */ }
      }
    } catch (cause) {
      this.fail(cause);
    }
  }

  async loadConversationList() {
    try { this.conversations = await fetchConversations(this.showArchived); }
    catch (cause) { this.fail(cause); }
  }

  async loadFolders() {
    try { this.folders = await fetchFolders(); }
    catch (cause) { this.fail(cause); }
  }

  async selectConversation(id: string) {
    if (!id) {
      this.clearConversation();
      return;
    }
    if (id === this.selectedConversationId && this.conversationDetail) return;
    if (id === this.loadingConversationId) return;
    for (const controller of this.monitorControllers.values()) controller.abort();
    this.monitorControllers.clear();
    this.loadingConversationId = id;
    this.selectedConversationId = id;
    this.conversationDetail = null;
    this.activeRun = null;
    this.liveText = '';
    this.liveReasoning = '';
    this.runError = '';
    this.toolActivity = '';
    this.webEvidence = [];
    this.selectedEvidenceIds = [];
    this.webWarnings = [];
    this.contextPanel = null;
    this.editingTitle = false;
    this.titleDraft = '';
    this.editingMessageId = '';
    this.messageDraft = this.readStorage(`eggui.draft.${id}`) ?? '';
    try {
      const pending = this.readStorage(`eggui.attachments.${id}`);
      this.pendingAttachments = pending ? JSON.parse(pending) as Attachment[] : [];
    } catch {
      this.pendingAttachments = [];
    }
    try {
      this.conversationDetail = await fetchConversation(id);
      this.instructionsDraft = this.conversationDetail.conversation.instructions ?? '';
      this.webEvidence = await conversationEvidence(id).catch(() => []);
      const savedDraft = await getDraft(id);
      if (savedDraft?.content) this.messageDraft = savedDraft.content;
      const previousRun = await latestRun(id);
      if (previousRun) {
        this.selectedConnectionId = previousRun.model_connection_id;
        this.selectedModelId = previousRun.model_id;
        this.liveText = previousRun.partial_text;
        this.liveReasoning = previousRun.partial_reasoning;
        this.activeRun = previousRun;
        if (!terminalStatuses.includes(previousRun.status)) void this.monitorRun(previousRun);
      }
      document.title = `${this.conversationDetail.conversation.title} · EggUI`;
      await tick();
      this.scrollToLatest();
    } catch (cause) {
      this.fail(cause);
    } finally {
      if (this.loadingConversationId === id) this.loadingConversationId = '';
    }
  }

  clearConversation() {
    for (const controller of this.monitorControllers.values()) controller.abort();
    this.monitorControllers.clear();
    this.selectedConversationId = '';
    this.conversationDetail = null;
    this.activeRun = null;
    this.liveText = '';
    this.liveReasoning = '';
    this.runError = '';
    this.toolActivity = '';
    this.webEvidence = [];
    this.selectedEvidenceIds = [];
    this.pendingAttachments = [];
    this.messageDraft = '';
    this.contextPanel = null;
    this.editingTitle = false;
    this.titleDraft = '';
    this.editingMessageId = '';
    document.title = 'EggUI';
  }

  openConversation(id: string) {
    this.closeSidebar();
    router.navigate(`/chat/${encodeURIComponent(id)}`);
  }

  async newConversation() {
    try {
      const created = await createConversation();
      this.conversations = [created, ...this.conversations];
      await this.selectConversation(created.id);
      router.navigate(`/chat/${encodeURIComponent(created.id)}`);
      this.closeSidebar();
      await tick();
      document.getElementById('message-draft')?.focus();
    } catch (cause) {
      this.fail(cause);
    }
  }

  async deleteConversation(id: string, title: string) {
    const yes = await confirmDialog.ask({
      title: 'Delete conversation?',
      message: `“${title}” and all of its branches, drafts, and attachments will be removed. This cannot be undone.`,
      confirmLabel: 'Delete conversation',
      danger: true
    });
    if (!yes) return;
    try {
      await deleteConversation(id);
      this.conversations = this.conversations.filter(item => item.id !== id);
      if (this.selectedConversationId === id) {
        router.navigate('/chat');
        this.clearConversation();
      }
      toasts.success('Conversation deleted.');
    } catch (cause) {
      this.fail(cause);
    }
  }

  async renameConversation(id: string, title: string) {
    if (!title.trim()) return;
    try {
      await patchConversation(id, { title: title.trim() });
      await Promise.all([this.refreshCurrentConversation(), this.loadConversationList()]);
      toasts.success('Conversation renamed.');
    } catch (cause) {
      this.fail(cause);
    }
  }

  async saveTitle(event: SubmitEvent) {
    event.preventDefault();
    if (!this.selectedConversationId || !this.titleDraft.trim()) return;
    try {
      await patchConversation(this.selectedConversationId, { title: this.titleDraft.trim() });
      await this.refreshCurrentConversation();
      this.editingTitle = false;
      await this.loadConversationList();
      toasts.success('Title saved.');
    } catch (cause) {
      this.fail(cause);
    }
  }

  startEditingTitle() {
    this.titleDraft = this.currentConversation?.title ?? '';
    this.editingTitle = true;
  }

  async beginRename(id: string, title: string) {
    if (this.selectedConversationId !== id) {
      await this.selectConversation(id);
      router.navigate(`/chat/${encodeURIComponent(id)}`);
    }
    this.titleDraft = title;
    this.editingTitle = true;
  }

  async togglePinned() {
    if (!this.conversationDetail) return;
    const conversation = this.conversationDetail.conversation;
    try {
      await updateOrganization(conversation.id, { pinned: !conversation.pinned });
      await Promise.all([this.refreshCurrentConversation(), this.loadConversationList()]);
      toasts.success(conversation.pinned ? 'Conversation unpinned.' : 'Conversation pinned.');
    } catch (cause) {
      this.fail(cause);
    }
  }

  async toggleArchived() {
    if (!this.conversationDetail) return;
    const conversation = this.conversationDetail.conversation;
    const wasArchived = conversation.archived;
    try {
      await updateOrganization(conversation.id, { archived: !wasArchived });
      await Promise.all([this.refreshCurrentConversation(), this.loadConversationList()]);
      if (!wasArchived && !this.showArchived) {
        router.navigate('/chat');
        this.clearConversation();
      }
      toasts.success(wasArchived ? 'Conversation restored.' : 'Conversation archived.');
    } catch (cause) {
      this.fail(cause);
    }
  }

  async moveConversationToFolder(id: string, folderId: string) {
    if (this.selectedConversationId !== id) {
      await this.selectConversation(id);
      router.navigate(`/chat/${encodeURIComponent(id)}`);
    }
    await this.moveToFolder(folderId);
  }

  async togglePinnedFor(id: string) {
    if (this.selectedConversationId !== id) {
      await this.selectConversation(id);
      router.navigate(`/chat/${encodeURIComponent(id)}`);
    }
    await this.togglePinned();
  }

  async toggleArchivedFor(id: string) {
    if (this.selectedConversationId !== id) {
      await this.selectConversation(id);
      router.navigate(`/chat/${encodeURIComponent(id)}`);
    }
    await this.toggleArchived();
  }

  toggleShowArchived() {
    this.showArchived = !this.showArchived;
    if (!this.showArchived && this.currentConversation?.archived) {
      router.navigate('/chat');
      this.clearConversation();
    }
    void this.loadConversationList();
  }

  async moveToFolder(folderId: string) {
    if (!this.selectedConversationId) return;
    try {
      if (folderId) await assignFolder(this.selectedConversationId, folderId);
      else await unfileConversation(this.selectedConversationId);
      await Promise.all([this.refreshCurrentConversation(), this.loadConversationList()]);
      toasts.success(folderId ? 'Conversation moved.' : 'Conversation removed from project.');
    } catch (cause) {
      this.fail(cause);
    }
  }

  async createFolder(name: string) {
    if (!name.trim()) return;
    try {
      await createFolderApi(name.trim());
      this.folderNameDraft = '';
      await this.loadFolders();
      toasts.success('Project created.');
    } catch (cause) {
      this.fail(cause);
    }
  }

  async refreshCurrentConversation() {
    if (!this.selectedConversationId) return;
    const id = this.selectedConversationId;
    this.conversationDetail = await fetchConversation(id);
    this.webEvidence = await conversationEvidence(id).catch(() => this.webEvidence);
    document.title = `${this.conversationDetail.conversation.title} · EggUI`;
  }

  async searchHistory(event?: SubmitEvent) {
    event?.preventDefault();
    if (!this.searchQuery.trim()) {
      this.searchResults = [];
      this.searchHasMore = false;
      return;
    }
    try {
      this.searchError = '';
      this.searchOffset = 0;
      this.searchResults = await searchMessages(this.searchQuery, 0, this.showArchived);
      this.searchHasMore = this.searchResults.length === 20;
    } catch (cause) {
      this.searchError = this.message(cause);
    }
  }

  async moreSearchResults() {
    if (!this.searchQuery.trim()) return;
    try {
      this.searchOffset += 20;
      const next = await searchMessages(this.searchQuery, this.searchOffset, this.showArchived);
      this.searchResults = [...this.searchResults, ...next];
      this.searchHasMore = next.length === 20;
    } catch (cause) {
      this.searchError = this.message(cause);
    }
  }

  async repairSearchIndex() {
    try {
      await rebuildSearchIndex();
      this.searchError = '';
      toasts.success('Local search index rebuilt.');
    } catch (cause) {
      this.searchError = this.message(cause);
    }
  }

  async openSearchResult(result: SearchResult) {
    this.searchDialogOpen = false;
    if (this.selectedConversationId !== result.conversation_id) {
      await this.selectConversation(result.conversation_id);
      router.navigate(`/chat/${encodeURIComponent(result.conversation_id)}`);
    }
    if (this.conversationDetail?.conversation.selected_branch_id !== result.branch_id) {
      await this.activateBranch(result.branch_id);
    }
    await tick();
    document.getElementById(`message-${result.message_id}`)?.scrollIntoView({ block: 'center' });
  }

  async saveInstructions(event: SubmitEvent) {
    event.preventDefault();
    if (!this.selectedConversationId) return;
    this.instructionsSaving = true;
    try {
      await patchConversation(this.selectedConversationId, { instructions: this.instructionsDraft });
      await this.refreshCurrentConversation();
      this.instructionsDraft = this.conversationDetail?.conversation.instructions ?? '';
      toasts.success('Instructions saved.');
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.instructionsSaving = false;
    }
  }

  async toggleModelWebSearch(checked: boolean) {
    if (!this.selectedConversationId || !this.eggsearchEnabled || !this.webSearchEnabled) return;
    try {
      await patchConversation(this.selectedConversationId, { model_web_search: checked });
      await this.refreshCurrentConversation();
    } catch (cause) {
      this.fail(cause);
    }
  }

  async loadModels(connectionId = this.selectedConnectionId) {
    if (!connectionId) return;
    this.checkingId = connectionId;
    try {
      const result = await fetchModels(connectionId);
      this.modelsByConnection[connectionId] = result;
      this.store(`eggui.models.${connectionId}`, JSON.stringify(result));
      if (connectionId === this.selectedConnectionId && !this.selectedModelId && result.length) {
        const preferred = this.defaultModel.startsWith(`${connectionId}:`) ? this.defaultModel.slice(connectionId.length + 1) : '';
        this.selectedModelId = result.some(item => item.id === preferred) ? preferred : result[0].id;
      }
      return result;
    } catch (cause) {
      this.fail(cause);
    } finally {
      if (this.checkingId === connectionId) this.checkingId = '';
    }
  }

  async sendMessage(event?: SubmitEvent) {
    event?.preventDefault();
    if (!this.canSend) return;
    this.runError = '';
    const directive = splitDeepResearchMention(this.messageDraft);
    try {
      if (!this.selectedConversationId) {
        const draft = this.messageDraft;
        const created = await createConversation();
        this.conversations = [created, ...this.conversations];
        await this.selectConversation(created.id);
        router.navigate(`/chat/${encodeURIComponent(created.id)}`);
        this.messageDraft = draft;
      }
      let run: Run;
      if (this.editingMessageId) {
        const branch = await createEditMessage(this.selectedConversationId, this.editingMessageId, directive.content, directive.tool);
        await this.refreshCurrentConversation();
        run = await generateFromMessage(branch.tip_message_id!, this.selectedConnectionId, this.selectedModelId);
        this.editingMessageId = '';
      } else {
        run = await startRun(this.selectedConversationId, {
          user_content: directive.content,
          tool: directive.tool,
          attachment_ids: this.pendingAttachments.map(item => item.id),
          evidence_ids: this.selectedEvidenceIds,
          model_connection_id: this.selectedConnectionId,
          model_id: this.selectedModelId
        });
      }
      this.removeStorage(`eggui.draft.${this.selectedConversationId}`);
      this.removeStorage(`eggui.attachments.${this.selectedConversationId}`);
      if (this.draftSaveTimer) clearTimeout(this.draftSaveTimer);
      await clearDraftApi(this.selectedConversationId);
      this.activeRun = run;
      this.liveText = '';
      this.liveReasoning = '';
      this.usage = { input: null, output: null };
      this.messageDraft = '';
      this.pendingAttachments = [];
      this.showJumpToLatest = false;
      await this.refreshCurrentConversation();
      await tick();
      this.scrollToLatest();
      void this.monitorRun(run);
    } catch (cause) {
      this.runError = this.message(cause);
    }
  }

  async runWebSearch(event: SubmitEvent) {
    event.preventDefault();
    if (!this.selectedConversationId || !this.webSearchQuery.trim() || !this.eggsearchEnabled) return;
    this.webSearchBusy = true;
    this.webWarnings = [];
    try {
      const response = await searchWeb(this.selectedConversationId, this.webSearchQuery);
      this.webEvidence = response.results;
      this.webWarnings = response.warnings;
      this.selectedEvidenceIds = [];
      this.contextPanel = 'sources';
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.webSearchBusy = false;
    }
  }

  async fetchWebSource(id: string) {
    if (!this.selectedConversationId) return;
    this.webSearchBusy = true;
    try {
      const fetched = await fetchEvidence(this.selectedConversationId, id);
      this.webEvidence = this.webEvidence.map(item => item.id === fetched.id ? fetched : item);
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.webSearchBusy = false;
    }
  }

  toggleEvidence(id: string) {
    this.selectedEvidenceIds = this.selectedEvidenceIds.includes(id)
      ? this.selectedEvidenceIds.filter(item => item !== id)
      : [...this.selectedEvidenceIds, id].slice(0, 5);
  }

  async uploadFiles(files: FileList | File[]) {
    if (!this.selectedConversationId) return;
    for (const file of Array.from(files)) {
      try {
        this.uploadProgress = { ...this.uploadProgress, [file.name]: 0 };
        const attachment = await uploadAttachment(file, percent => {
          this.uploadProgress = { ...this.uploadProgress, [file.name]: percent };
        });
        this.pendingAttachments = [...this.pendingAttachments, attachment];
        this.store(`eggui.attachments.${this.selectedConversationId}`, JSON.stringify(this.pendingAttachments));
      } catch (cause) {
        this.fail(cause);
      } finally {
        const next = { ...this.uploadProgress };
        delete next[file.name];
        this.uploadProgress = next;
      }
    }
  }

  async addAttachments(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    await this.uploadFiles(Array.from(input.files ?? []));
    input.value = '';
  }

  dropAttachments(event: DragEvent) {
    event.preventDefault();
    if (event.dataTransfer?.files.length) void this.uploadFiles(event.dataTransfer.files);
  }

  async removePendingAttachment(id: string) {
    try {
      await deleteAttachment(id);
      this.pendingAttachments = this.pendingAttachments.filter(item => item.id !== id);
      if (this.selectedConversationId) {
        this.store(`eggui.attachments.${this.selectedConversationId}`, JSON.stringify(this.pendingAttachments));
      }
    } catch (cause) {
      this.fail(cause);
    }
  }

  async retryLastRun() {
    if (!this.activeRun || this.activeRun.status !== 'failed') return;
    this.runError = '';
    try {
      const run = await createRetryRun(this.activeRun.id);
      this.activeRun = run;
      this.liveText = '';
      this.liveReasoning = '';
      this.usage = { input: null, output: null };
      await tick();
      void this.monitorRun(run);
    } catch (cause) {
      this.fail(cause);
    }
  }

  async editPrompt(id: string, content: string) {
    this.editingMessageId = id;
    this.messageDraft = content;
    await tick();
    document.getElementById('message-draft')?.focus();
  }

  cancelEdit() {
    this.editingMessageId = '';
    this.messageDraft = '';
  }

  async regenerate(id: string) {
    if (!this.selectedConnectionId || !this.selectedModelId) {
      toasts.error('Choose a connection and model before regenerating.');
      return;
    }
    this.runError = '';
    try {
      const run = await regenerateMessage(id, this.selectedConnectionId, this.selectedModelId);
      this.activeRun = run;
      this.liveText = '';
      this.liveReasoning = '';
      this.usage = { input: null, output: null };
      await this.refreshCurrentConversation();
      await tick();
      void this.monitorRun(run);
    } catch (cause) {
      this.fail(cause);
    }
  }

  async branchInNewChat(messageId: string) {
    if (this.isGenerating) return;
    this.runError = '';
    try {
      const created = await branchMessage(messageId);
      this.conversations = [created, ...this.conversations.filter(item => item.id !== created.id)];
      await this.selectConversation(created.id);
      router.navigate(`/chat/${encodeURIComponent(created.id)}`);
      toasts.success('Branched into a new chat.');
    } catch (cause) {
      this.fail(cause);
    }
  }

  async changeBranch(event: Event) {
    const branchId = (event.currentTarget as HTMLSelectElement).value;
    await this.activateBranch(branchId);
  }

  async activateBranch(branchId: string) {
    if (!this.selectedConversationId) return;
    try {
      const oldRunId = this.activeRun?.id;
      if (oldRunId) {
        this.monitorControllers.get(oldRunId)?.abort();
        this.monitorControllers.delete(oldRunId);
      }
      this.activeRun = null;
      this.liveText = '';
      this.liveReasoning = '';
      this.toolActivity = '';
      await selectBranch(this.selectedConversationId, branchId);
      this.conversationDetail = await fetchConversation(this.selectedConversationId);
      const branchRun = await latestRun(this.selectedConversationId);
      if (branchRun) {
        this.activeRun = branchRun;
        this.selectedConnectionId = branchRun.model_connection_id;
        this.selectedModelId = branchRun.model_id;
        this.liveText = branchRun.partial_text;
        this.liveReasoning = branchRun.partial_reasoning;
        if (!terminalStatuses.includes(branchRun.status)) void this.monitorRun(branchRun);
      }
      await tick();
      this.scrollToLatest();
    } catch (cause) {
      this.fail(cause);
    }
  }

  async monitorRun(run: Run) {
    if (this.monitorControllers.has(run.id)) return;
    this.toolActivity = '';
    void this.loadConversationList();
    let cursor = run.last_sequence;
    let attempts = 0;
    while (this.activeRun?.id === run.id && this.activeRun && !terminalStatuses.includes(this.activeRun.status)) {
      const controller = new AbortController();
      this.monitorControllers.set(run.id, controller);
      try {
        attempts = 0;
        const received = await streamRunEvents(run.id, cursor, controller.signal, item => {
          if (this.activeRun?.id !== run.id) return;
          cursor = item.sequence;
          if (item.event.type === 'completed') {
            this.flushLiveText();
            this.activeRun = { ...this.activeRun!, status: 'completed', last_sequence: cursor };
          } else if (item.event.type === 'cancelled') {
            this.flushLiveText();
            this.activeRun = { ...this.activeRun!, status: 'cancelled', last_sequence: cursor };
          } else if (item.event.type === 'failed') {
            this.flushLiveText();
            this.activeRun = { ...this.activeRun!, status: 'failed', last_sequence: cursor };
            this.runError = item.event.message;
          } else if (item.event.type === 'interrupted') {
            this.flushLiveText();
            this.activeRun = { ...this.activeRun!, status: 'interrupted', last_sequence: cursor };
          } else if (item.event.type === 'usage') {
            this.usage = { input: item.event.input_tokens, output: item.event.output_tokens };
            this.activeRun = { ...this.activeRun!, last_sequence: cursor };
          } else if (item.event.type === 'tool_activity') {
            this.toolActivity = item.event.label;
            this.activeRun = { ...this.activeRun!, last_sequence: cursor };
          } else if (item.event.type === 'tool_calls_ready') {
            this.activeRun = { ...this.activeRun!, last_sequence: cursor };
          } else {
            if (item.event.type === 'text_delta') this.bufferedText += item.event.text;
            if (item.event.type === 'reasoning_delta') this.bufferedReasoning += item.event.text;
            if (this.messageListElement) {
              this.autoFollowOutput = this.messageListElement.scrollHeight - this.messageListElement.scrollTop - this.messageListElement.clientHeight < 80;
            }
            if (!this.renderScheduled) {
              this.renderScheduled = true;
              requestAnimationFrame(() => this.flushLiveText());
            }
            this.activeRun = { ...this.activeRun!, last_sequence: cursor };
          }
        });
        if (!received) await new Promise(resolve => setTimeout(resolve, 250));
      } catch (cause) {
        if (controller.signal.aborted) return;
        attempts += 1;
        if (attempts > 8) {
          this.runError = this.message(cause);
          return;
        }
        await new Promise(resolve => setTimeout(resolve, 400));
      } finally {
        if (this.monitorControllers.get(run.id) === controller) this.monitorControllers.delete(run.id);
      }
    }
    if (this.selectedConversationId === run.conversation_id) {
      await this.refreshCurrentConversation();
      await tick();
      this.scrollToLatest();
      await this.loadConversationList();
    }
  }

  flushLiveText() {
    const shouldFollow = this.autoFollowOutput;
    if (this.bufferedText) {
      this.liveText += this.bufferedText;
      this.bufferedText = '';
    }
    if (this.bufferedReasoning) {
      this.liveReasoning += this.bufferedReasoning;
      this.bufferedReasoning = '';
    }
    this.renderScheduled = false;
    if (shouldFollow) void tick().then(() => this.scrollToLatest());
    this.autoFollowOutput = true;
  }

  scrollToLatest() {
    if (!this.messageListElement) return;
    this.messageListElement.scrollTop = this.messageListElement.scrollHeight;
    this.showJumpToLatest = false;
  }

  handleMessageScroll() {
    if (!this.messageListElement) return;
    const distance = this.messageListElement.scrollHeight - this.messageListElement.scrollTop - this.messageListElement.clientHeight;
    this.showJumpToLatest = distance > 120;
    this.autoFollowOutput = distance < 80;
  }

  async stopGeneration() {
    if (!this.activeRun) return;
    this.stopping = true;
    try { this.activeRun = await cancelRun(this.activeRun.id); }
    catch (cause) { this.fail(cause); }
    finally { this.stopping = false; }
  }

  messageContent(contentJson: string) {
    try {
      const parts = JSON.parse(contentJson) as Array<{ text?: string }>;
      return parts.map(part => part.text ?? '').join('');
    } catch {
      return '';
    }
  }

  messageTools(contentJson: string) {
    try {
      return (JSON.parse(contentJson) as Array<{ type?: string; name?: string }>)
        .filter(part => part.type === 'tool' && part.name)
        .map(part => part.name!);
    } catch {
      return [];
    }
  }

  messageAttachments(contentJson: string) {
    try {
      return (JSON.parse(contentJson) as Array<{ type?: string; attachment_id?: string; name?: string; media_type?: string }>)
        .filter(part => part.type === 'attachment' && part.attachment_id)
        .map(part => ({ attachment_id: part.attachment_id!, name: part.name, media_type: part.media_type }));
    } catch {
      return [];
    }
  }

  composerKey(event: KeyboardEvent) {
    if (event.key === 'Enter' && !event.shiftKey && !event.isComposing && !this.isGenerating) {
      event.preventDefault();
      (event.currentTarget as HTMLTextAreaElement).form?.requestSubmit();
    }
  }

  renderMessage(source: string) {
    return renderMarkdown(source, this.webEvidence);
  }

  get liveMarkdown(): string {
    return renderMarkdown(this.liveText, this.webEvidence);
  }

  async copyCode(event: MouseEvent) {
    const button = (event.target as HTMLElement).closest<HTMLButtonElement>('button[data-copy-code]');
    if (!button) return;
    const code = button.closest('.code-block')?.querySelector('pre code')?.textContent ?? '';
    await this.copyMessage(code);
    button.textContent = 'Copied';
    setTimeout(() => { button.textContent = 'Copy code'; }, 1400);
  }

  async copyMessage(value: string) {
    try {
      await navigator.clipboard.writeText(value);
      toasts.success('Copied to clipboard.');
    } catch {
      toasts.error('Clipboard access is unavailable in this browser.');
    }
  }

  saveDraft(event: Event) {
    this.saveDraftValue((event.currentTarget as HTMLTextAreaElement).value);
  }

  saveDraftValue(content: string) {
    if (!this.selectedConversationId) return;
    const id = this.selectedConversationId;
    this.store(`eggui.draft.${id}`, content);
    if (this.draftSaveTimer) clearTimeout(this.draftSaveTimer);
    this.draftSaveTimer = setTimeout(() => { void saveDraftApi(id, content).catch(() => {}); }, 300);
  }

  async downloadExport() {
    try {
      const bundle = await exportBundle();
      const url = URL.createObjectURL(new Blob([JSON.stringify(bundle, null, 2)], { type: 'application/json' }));
      const link = document.createElement('a');
      link.href = url;
      link.download = `eggui-export-${new Date().toISOString().slice(0, 10)}.json`;
      link.click();
      URL.revokeObjectURL(url);
      toasts.success('Conversation export downloaded.');
    } catch (cause) {
      this.fail(cause);
    }
  }

  selectImportFile(event: Event) {
    this.importPreview = '';
    this.importBundleDraft = null;
    this.importFile = (event.currentTarget as HTMLInputElement).files?.[0] ?? null;
  }

  async preflightImport(event: SubmitEvent) {
    event.preventDefault();
    if (!this.importFile) return;
    if (this.importFile.size > 32 * 1024 * 1024) {
      toasts.error('Import files are limited to 32 MiB.');
      return;
    }
    try {
      const bundle = JSON.parse(await this.importFile.text()) as PortableBundle;
      const result = await importBundle(bundle, this.importMode, true);
      this.importBundleDraft = bundle;
      const p = result.preview;
      this.importPreview = `${p.conversations} conversations, ${p.branches} branches, ${p.messages} messages, ${p.runs} runs; ${p.existing_id_conflicts ?? 0} conversation ID conflicts will be remapped.`;
    } catch (cause) {
      this.fail(cause);
    }
  }

  async applyImport() {
    if (!this.importBundleDraft) return;
    if (this.importMode === 'replace') {
      const yes = await confirmDialog.ask({
        title: 'Replace local conversations?',
        message: 'This import removes the existing conversations in this local data directory before applying the archive. Export a backup first if you need the current history.',
        confirmLabel: 'Replace conversations',
        danger: true
      });
      if (!yes) return;
    }
    this.importing = true;
    try {
      await importBundle(this.importBundleDraft, this.importMode, false);
      this.importBundleDraft = null;
      this.importPreview = 'Import complete. Existing records were preserved according to the selected mode.';
      if (this.importMode === 'replace') {
        this.clearConversation();
        document.title = 'Settings · EggUI';
      }
      await Promise.all([this.loadConversationList(), this.loadFolders()]);
      toasts.success('Import complete.');
    } catch (cause) {
      this.fail(cause);
    } finally {
      this.importing = false;
    }
  }

  applySavedDefault() {
    if (this.selectedConnectionId) return;
    const separator = this.defaultModel.indexOf(':');
    if (separator <= 0) return;
    const connectionId = this.defaultModel.slice(0, separator);
    const modelId = this.defaultModel.slice(separator + 1);
    if (!modelId || !this.connections.some(item => item.id === connectionId)) return;
    this.selectedConnectionId = connectionId;
    this.selectedModelId = modelId;
  }

  chooseDefault(connection: Connection, model: Model) {
    this.defaultModel = `${connection.id}:${model.id}`;
    this.store('eggui.defaultModel', this.defaultModel);
    toasts.success(`${model.id} is now your default model.`);
  }

  toggleFavorite(connection: Connection, model: Model) {
    const key = `${connection.id}:${model.id}`;
    this.favoriteModels = this.favoriteModels.includes(key)
      ? this.favoriteModels.filter(item => item !== key)
      : [...this.favoriteModels, key];
    this.store('eggui.favoriteModels', JSON.stringify(this.favoriteModels));
  }

  openConnectionEditor(connection?: Connection) {
    this.rememberFocus();
    this.connectionEditorId = connection?.id ?? '';
    this.connectionHasCredentials = connection?.authentication_configured ?? false;
    this.connectionError = '';
    this.connectionForm = connection
      ? {
          name: connection.name,
          base_url: connection.base_url,
          models_url: connection.models_url ?? '',
          api_key_env: '',
          api_key: '',
          clear_credentials: false,
          send_opencode_session: connection.send_opencode_session
        }
      : emptyConnectionForm();
    this.connectionEditorOpen = true;
  }

  closeConnectionEditor() {
    this.connectionEditorOpen = false;
    this.connectionError = '';
    this.restoreFocus();
  }

  applyProviderPreset(preset: ProviderPreset) {
    if (preset === 'ollama') {
      this.connectionForm = { ...this.connectionForm, name: this.connectionForm.name || 'Ollama', base_url: 'http://127.0.0.1:11434/v1', models_url: '', send_opencode_session: false };
    } else if (preset === 'lmstudio') {
      this.connectionForm = { ...this.connectionForm, name: this.connectionForm.name || 'LM Studio', base_url: 'http://127.0.0.1:1234/v1', models_url: '', send_opencode_session: false };
    } else if (preset === 'opencode') {
      this.connectionForm = {
        ...this.connectionForm,
        name: this.connectionForm.name || 'OpenCode Go',
        base_url: 'https://opencode.ai/inference/go/openai/v1',
        models_url: 'https://opencode.ai/inference/go/v1/models',
        send_opencode_session: true
      };
    }
  }

  async saveConnection(event?: SubmitEvent) {
    event?.preventDefault();
    this.connectionError = '';
    try {
      if (this.connectionForm.api_key.trim() && !window.isSecureContext) {
        throw new Error('Use localhost or HTTPS before entering an API key. This page is using an unencrypted connection.');
      }
      const input = {
        name: this.connectionForm.name.trim(),
        base_url: this.connectionForm.base_url.trim(),
        ...(this.connectionForm.models_url.trim() ? { models_url: this.connectionForm.models_url.trim() } : {}),
        ...(this.connectionEditorId && !this.connectionForm.models_url.trim() ? { clear_models_url: true } : {}),
        ...(this.connectionForm.api_key_env.trim() ? { api_key_env: this.connectionForm.api_key_env.trim() } : {}),
        ...(this.connectionForm.api_key.trim() ? { api_key: this.connectionForm.api_key.trim() } : {}),
        ...(this.connectionForm.clear_credentials ? { clear_credentials: true } : {}),
        send_opencode_session: this.connectionForm.send_opencode_session
      };
      const saved = await saveConnection(input, this.connectionEditorId || undefined);
      await this.loadConnections();
      this.connectionEditorOpen = false;
      this.connectionEditorId = '';
      this.connectionHasCredentials = false;
      this.connectionForm = emptyConnectionForm();
      toasts.success(`${saved.name} saved.`);
    } catch (cause) {
      this.connectionError = this.message(cause);
    }
  }

  async removeConnection(connection: Connection) {
    const yes = await confirmDialog.ask({
      title: 'Remove connection?',
      message: `Remove “${connection.name}”? Saved credentials for this connection will also be removed. Conversations are not deleted.`,
      confirmLabel: 'Remove connection',
      danger: true
    });
    if (!yes) return;
    try {
      await deleteConnection(connection.id);
      this.connections = this.connections.filter(item => item.id !== connection.id);
      delete this.modelsByConnection[connection.id];
      this.removeStorage(`eggui.models.${connection.id}`);
      if (this.selectedConnectionId === connection.id) {
        this.selectedConnectionId = '';
        this.selectedModelId = '';
      }
      toasts.success(`${connection.name} removed.`);
    } catch (cause) {
      this.fail(cause);
    }
  }

  async testConnection(connection: Connection) {
    this.checkingId = connection.id;
    try {
      const result = await checkConnection(connection.id);
      this.modelsByConnection[connection.id] = await fetchModels(connection.id);
      this.store(`eggui.models.${connection.id}`, JSON.stringify(this.modelsByConnection[connection.id]));
      toasts.success(`Connected. ${result.model_count} model${result.model_count === 1 ? '' : 's'} found.`);
    } catch (cause) {
      this.fail(cause);
    } finally {
      if (this.checkingId === connection.id) this.checkingId = '';
    }
  }

  selectConnection(connectionId: string) {
    this.selectedConnectionId = connectionId;
    this.selectedModelId = '';
    void this.loadModels(connectionId);
  }

  openSidebar() {
    this.rememberFocus();
    this.sidebarOpen = true;
  }

  closeSidebar() {
    this.sidebarOpen = false;
    this.restoreFocus();
  }

  openCommand() {
    this.rememberFocus();
    this.commandOpen = true;
  }

  closeCommand() {
    this.commandOpen = false;
    this.restoreFocus();
  }

  openSearchDialog() {
    this.rememberFocus();
    this.searchDialogOpen = true;
  }

  closeSearchDialog() {
    this.searchDialogOpen = false;
    this.restoreFocus();
  }

  toggleContextPanel(panel: 'instructions' | 'sources' | 'details') {
    this.contextPanel = this.contextPanel === panel ? null : panel;
  }

  openSources() {
    if (!this.selectedConversationId) return;
    this.contextPanel = 'sources';
  }

  closeContextPanel() {
    this.contextPanel = null;
  }

  openFolderFilter(folderId: string | null) {
    this.selectedFolderId = folderId;
  }

  private onDocumentClick = (event: MouseEvent) => {
    void this.copyCode(event);
  };

  private onGlobalKeydown = (event: KeyboardEvent) => {
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'k') {
      event.preventDefault();
      this.openCommand();
    }
  };

  private rememberFocus() {
    if (typeof document !== 'undefined' && document.activeElement instanceof HTMLElement) {
      this.focusReturn = document.activeElement;
    }
  }

  private restoreFocus() {
    const target = this.focusReturn;
    this.focusReturn = null;
    if (target) requestAnimationFrame(() => target.focus());
  }

  private fail(cause: unknown) {
    toasts.error(this.message(cause));
  }

  private message(cause: unknown): string {
    return cause instanceof Error ? cause.message : 'The request could not be completed.';
  }

  private readStorage(key: string): string | null {
    try { return localStorage.getItem(key); } catch { return null; }
  }

  private store(key: string, value: string) {
    try { localStorage.setItem(key, value); } catch { /* Preferences remain in memory. */ }
  }

  private removeStorage(key: string) {
    try { localStorage.removeItem(key); } catch { /* Nothing else to do. */ }
  }
}

export const app = new AppState();
