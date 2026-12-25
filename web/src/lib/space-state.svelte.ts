import {
  addPageSource as addPageSourceApi,
  applyPageProposal as applyPageProposalApi,
  archivePage as archivePageApi,
  attachPageAsset,
  createPage as createPageApi,
  detachPageAsset,
  exportPageMarkdown,
  getPage,
  listPageChats,
  listPageProposals,
  listPageRevisions,
  listPageSources,
  listPageWatches,
  listPages,
  pageSourceValidationError,
  rejectPageProposal as rejectPageProposalApi,
  removePageSource as removePageSourceApi,
  reorderPage as reorderPageApi,
  restorePage as restorePageApi,
  restorePageRevision,
  SpaceApiError,
  togglePageChecklist,
  updatePage,
  type CreatePageSourceInput,
  type Page,
  type PageAsset,
  type PageChatSummary,
  type PageDetail,
  type PageProposal,
  type PageRevision,
  type PageSource,
  type PageSourceValidationContext,
  type PageSummary
} from './space-api';
import { appendedDraftNotice, mergeAppendedDraft } from './components/space/page-merge';

export type PageTreeNode = { page: PageSummary; children: PageTreeNode[] };

/**
 * The outcome of opening a page head.
 *
 * `superseded` is not a failure: a newer open replaced this one and owns the
 * state, so the caller must not undo it. `failed` is a real load error or a
 * declined discard, and only then may the caller fall back.
 */
export type OpenPageResult = 'opened' | 'superseded' | 'failed';

/**
 * The outcome of a live head read.
 *
 * `reloaded` is a clean page taking a write, `merged` is an append-only
 * write folded into the owner's draft, and `conflict` is anything else.
 */
export type HeadOutcome = 'unchanged' | 'reloaded' | 'merged' | 'conflict';

export function buildPageTree(pages: PageSummary[]): PageTreeNode[] {
  const nodes = new Map<string, PageTreeNode>();
  for (const page of pages) nodes.set(page.id, { page, children: [] });
  const roots: PageTreeNode[] = [];
  for (const page of pages) {
    const node = nodes.get(page.id)!;
    const parent = page.parent_id ? nodes.get(page.parent_id) : undefined;
    if (parent) parent.children.push(node);
    else roots.push(node);
  }
  // Walking the server's list order preserves the owner's sibling order while
  // grouping children under their parent.
  return roots;
}

export function isPageAttachmentId(value: string): boolean {
  return /^[0-9a-f]{8}-[0-9a-f]{4}-[1-8][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i.test(value);
}

export function pageAttachmentUrl(attachmentId: string): string | null {
  if (!isPageAttachmentId(attachmentId)) return null;
  const path = '/api/v1/attachments/' + encodeURIComponent(attachmentId);
  if (typeof window === 'undefined') return path;
  const target = new URL(path, window.location.origin);
  return target.origin === window.location.origin && target.pathname === path ? path : null;
}

function markdownLabel(value: string): string {
  return value.replace(/\\/g, '\\\\').replace(/\[/g, '\\[').replace(/\]/g, '\\]')
    .split(String.fromCharCode(96)).join('\\' + String.fromCharCode(96))
    .replace(/[\r\n]+/g, ' ');
}

function messageOf(cause: unknown, fallback: string): string {
  return cause instanceof Error && cause.message ? cause.message : fallback;
}

function descendantsOf(pages: PageSummary[], rootId: string): Set<string> {
  const found = new Set<string>([rootId]);
  let changed = true;
  while (changed) {
    changed = false;
    for (const page of pages) {
      if (page.parent_id && found.has(page.parent_id) && !found.has(page.id)) {
        found.add(page.id);
        changed = true;
      }
    }
  }
  return found;
}

class SpaceState {
  pages = $state<PageSummary[]>([]);
  current = $state<PageDetail | null>(null);
  draftTitle = $state('');
  draftBody = $state('');
  /**
   * The body the draft was built from.
   *
   * The merge rule needs the base the owner's text started from: a head that
   * extends it is an append, and anything else is a conflict.
   */
  draftBaseBody = $state('');
  /** The notice naming the write that landed beside the page. */
  headNotice = $state('');
  revisions = $state<PageRevision[]>([]);
  sources = $state<PageSource[]>([]);
  proposals = $state<PageProposal[]>([]);
  proposalBaseRevisions = $state<PageRevision[]>([]);
  sourcesError = $state('');
  proposalsError = $state('');
  loadingSources = $state(false);
  loadingProposals = $state(false);
  addingSource = $state(false);
  applyingProposalId = $state<string | null>(null);
  rejectingProposalId = $state<string | null>(null);
  autoApplyBusy = $state(false);
  appliedProposalRevision = $state<number | null>(null);
  private sourceLoadToken = 0;
  private proposalLoadToken = 0;
  private livingPageId = $state<string | null>(null);
  pageChats = $state<PageChatSummary[]>([]);
  pageChatsPageId = $state<string | null>(null);
  loadingPageChats = $state(false);
  pageChatsError = $state('');
  loading = $state(false);
  loadingRevisions = $state(false);
  saving = $state(false);
  error = $state('');
  conflict = $state<{ currentRevision: number; currentBodySha256: string; sourceRunId?: string | null } | null>(null);
  checklistNotice = $state('');
  showArchived = $state(false);
  // Which branches of the tree are open. The state belongs to Space and not
  // to the tree component, so the tree keeps its shape while the owner looks
  // at the Files view and comes back.
  expandedPageIds = $state<string[]>([]);
  // The list refresh and the head read have their own tokens: a list
  // refresh must not cancel a head read, and a head read must not cancel a
  // list refresh. Sharing one token made a refreshed tree lose its newest
  // parent link, so a page that had been moved stayed nested in the tree.
  private loadToken = 0;
  private pageToken = 0;
  private openPromise: Promise<OpenPageResult> | null = null;
  private pageChatLoadToken = 0;
  private headCheckToken = 0;

  get dirty(): boolean {
    return Boolean(this.current && (this.draftTitle !== this.current.title || this.draftBody !== this.current.body_md));
  }

  get tree(): PageTreeNode[] {
    return buildPageTree(this.pages.filter(page => this.showArchived || page.archived_at_ms === null));
  }

  isExpanded(id: string): boolean {
    return this.expandedPageIds.includes(id);
  }

  toggleExpanded(id: string): void {
    this.expandedPageIds = this.isExpanded(id)
      ? this.expandedPageIds.filter(item => item !== id)
      : [...this.expandedPageIds, id];
  }

  confirmLeave(): boolean {
    return !this.dirty || (typeof window !== 'undefined' && window.confirm('Discard your unsaved page changes?'));
  }

  async loadPages(): Promise<void> {
    const token = ++this.loadToken;
    this.loading = true;
    this.error = '';
    try {
      const readAll = async (archived?: boolean) => {
        const all: PageSummary[] = [];
        for (let offset = 0; offset < 1000; offset += 100) {
          const batch = await listPages({ limit: 100, offset, ...(archived === undefined ? {} : { archived }) });
          all.push(...batch);
          if (batch.length < 100) break;
        }
        return all;
      };
      let active = await readAll(false);
      let archived: PageSummary[] = [];
      if (this.showArchived) archived = await readAll(true);
      if (token !== this.loadToken) return;
      const byId = new Map([...active, ...archived].map(page => [page.id, page]));
      this.pages = [...byId.values()];
    } catch (cause) {
      if (token === this.loadToken) this.error = messageOf(cause, 'Pages could not be loaded.');
    } finally {
      if (token === this.loadToken) this.loading = false;
    }
  }

  async reorderPage(id: string, direction: 'up' | 'down'): Promise<boolean> {
    const page = this.pages.find(item => item.id === id);
    if (!page || page.archived_at_ms !== null) return false;
    this.error = '';
    try {
      const siblingOrder = await reorderPageApi(id, direction);
      const currentById = new Map(this.pages.map(item => [item.id, item]));
      const visibleOrder = siblingOrder
        .filter(item => currentById.has(item.id))
        .map(item => currentById.get(item.id)!);
      const siblingIds = new Set(visibleOrder.map(item => item.id));
      let nextSibling = 0;
      this.pages = this.pages.map(item => siblingIds.has(item.id) ? visibleOrder[nextSibling++] : item);
      return true;
    } catch (cause) {
      this.error = messageOf(cause, 'The page order could not be changed.');
      return false;
    }
  }

  async openPage(id: string | null, guard = true, force = false): Promise<OpenPageResult> {
    const run = this.runOpenPage(id, guard, force);
    // The open that is running owns the state. A caller that needs the head
    // waits for it instead of starting a second one, which would supersede it.
    this.openPromise = run;
    try {
      return await run;
    } finally {
      if (this.openPromise === run) this.openPromise = null;
    }
  }

  private async runOpenPage(id: string | null, guard: boolean, force: boolean): Promise<OpenPageResult> {
    // A forced open re-reads the head even when the page is already open, so
    // a write that landed elsewhere (an agent edit, another tab) is shown.
    if (!force && id === this.current?.id) {
      if (id && this.livingPageId !== id) void this.loadLivingData(id);
      return 'opened';
    }
    if (guard && !this.confirmLeave()) return 'failed';
    this.headCheckToken += 1;
    this.error = '';
    this.conflict = null;
    this.revisions = [];
    this.loadingRevisions = false;
    this.saving = false;
    this.checklistNotice = '';
    this.pageChatLoadToken += 1;
    this.pageChats = [];
    this.pageChatsPageId = null;
    this.loadingPageChats = false;
    this.pageChatsError = '';
    if (!id) {
      this.current = null;
      this.draftTitle = '';
      this.draftBody = '';
      this.draftBaseBody = '';
      this.headNotice = '';
      this.livingPageId = null;
      this.sources = [];
      this.proposals = [];
      this.proposalBaseRevisions = [];
      this.appliedProposalRevision = null;
      this.sourceLoadToken += 1;
      this.proposalLoadToken += 1;
      return 'opened';
    }
    const token = ++this.pageToken;
    this.loading = true;
    try {
      const page = await getPage(id);
      // A newer open replaced this one and owns the state. This one must not
      // undo it, and it is not a failure the caller has to recover from.
      if (token !== this.pageToken) return 'superseded';
      this.current = page;
      this.draftTitle = page.title;
      this.draftBody = page.body_md;
      this.draftBaseBody = page.body_md;
      this.headNotice = '';
      this.appliedProposalRevision = null;
      void this.loadPageChats(id);
      void this.loadLivingData(id);
      return 'opened';
    } catch (cause) {
      if (token === this.pageToken) this.error = messageOf(cause, 'This page could not be loaded.');
      return token === this.pageToken ? 'failed' : 'superseded';
    } finally {
      if (token === this.pageToken) this.loading = false;
    }
  }

  /**
   * The head of a page, read when that page is not the open one.
   *
   * The toolbar acts on the page in the URL, which can be a page the owner
   * has just clicked in the tree. Its head is read before it is written to,
   * so the revision that guards the write is the revision of the head the
   * owner is looking at.
   */
  async ensureCurrent(id: string): Promise<Page | null> {
    if (this.openPromise) await this.openPromise;
    if (this.current?.id === id) return this.current;
    const result = await this.openPage(id, false, true);
    if (result !== 'opened') return null;
    return this.current?.id === id ? this.current : null;
  }

  async create(title = 'Untitled page', parentId: string | null = null): Promise<Page | null> {
    if (!this.confirmLeave()) return null;
    this.error = '';
    try {
      const page = await createPageApi({ title, parent_id: parentId ?? undefined });
      await this.loadPages();
      await this.openPage(page.id, false);
      return page;
    } catch (cause) {
      this.error = messageOf(cause, 'The page could not be created.');
      return null;
    }
  }

  async save(): Promise<boolean> {
    const page = this.current;
    if (!page || !this.dirty || this.saving) return false;
    const title = this.draftTitle.trim();
    if (!title) {
      this.error = 'A page title is required.';
      return false;
    }
    const pageId = page.id;
    const token = this.pageToken;
    const body = this.draftBody;
    const stillCurrent = () => token === this.pageToken && this.current?.id === pageId;
    this.saving = true;
    this.headCheckToken += 1;
    this.error = '';
    this.conflict = null;
    try {
      const saved = await updatePage(pageId, {
        title,
        body_md: body,
        expected_revision: page.revision
      });
      // The owner can open another page while the write is in flight; the
      // saved revision belongs to this page only.
      if (!stillCurrent()) {
        await this.loadPages();
        return true;
      }
      this.current = { ...page, ...saved };
      this.draftTitle = saved.title;
      this.draftBody = saved.body_md;
      this.draftBaseBody = saved.body_md;
      this.headNotice = '';
      await this.loadPages();
      return true;
    } catch (cause) {
      if (!stillCurrent()) return false;
      if (cause instanceof SpaceApiError && cause.status === 409 && cause.code === 'page_revision_conflict') {
        this.conflict = {
          currentRevision: cause.currentRevision ?? page.revision,
          currentBodySha256: cause.currentBodySha256 ?? '',
          sourceRunId: cause.sourceRunId ?? null
        };
        this.error = 'This page changed elsewhere. Your draft is still here.';
      } else {
        this.error = messageOf(cause, 'The page could not be saved.');
      }
      return false;
    } finally {
      if (token === this.pageToken) this.saving = false;
    }
  }

  /**
   * Check or uncheck one checklist item.
   *
   * The write is line addressed and revision checked. A stale revision leaves
   * the draft alone and fills the conflict shape the editor already shows.
   */
  async toggleChecklist(line: number, checked: boolean, expectText: string): Promise<boolean> {
    const page = this.current;
    if (!page) return false;
    const pageId = page.id;
    const token = this.pageToken;
    const stillCurrent = () => token === this.pageToken && this.current?.id === pageId;
    this.headCheckToken += 1;
    this.error = '';
    this.conflict = null;
    this.checklistNotice = '';
    try {
      const saved = await togglePageChecklist(pageId, {
        expected_revision: page.revision,
        line,
        checked,
        expect_text: expectText
      });
      if (!stillCurrent()) {
        await this.loadPages();
        return true;
      }
      this.current = { ...page, ...saved };
      this.draftTitle = saved.title;
      this.draftBody = saved.body_md;
      this.draftBaseBody = saved.body_md;
      await this.loadPages();
      if (stillCurrent()) {
        this.checklistNotice =
          (checked ? 'Checked' : 'Unchecked') + ' “' + expectText + '”. Revision ' + saved.revision + '.';
      }
      return true;
    } catch (cause) {
      if (!stillCurrent()) return false;
      if (cause instanceof SpaceApiError && cause.status === 409 && cause.code === 'page_revision_conflict') {
        this.conflict = {
          currentRevision: cause.currentRevision ?? page.revision,
          currentBodySha256: cause.currentBodySha256 ?? '',
          sourceRunId: cause.sourceRunId ?? null
        };
        this.error = 'This page changed elsewhere. Your draft is still here.';
      } else {
        this.error = messageOf(cause, 'The checklist item could not be changed.');
      }
      return false;
    }
  }

  async reloadCurrent(): Promise<void> {
    const id = this.current?.id;
    if (id) await this.openPage(id, false, true);
  }

  /**
   * Take a page the server just wrote.
   *
   * The undo restores a revision, and a write the owner did not make never
   * replaces the owner's draft: a dirty draft is left exactly as it is.
   */
  async adoptHead(head: Page): Promise<void> {
    const page = this.current;
    // A restore can finish after the owner moved to another page or after a
    // newer write landed; a stale head never replaces that state.
    if (!page || page.id !== head.id || head.revision < page.revision) return;
    this.headCheckToken += 1;
    const wasDirty = this.dirty;
    this.current = { ...page, ...head };
    if (!wasDirty) {
      this.draftTitle = head.title;
      this.draftBody = head.body_md;
      this.draftBaseBody = head.body_md;
    }
    await this.loadPages();
  }

  /**
   * Read the page head and settle what the owner sees.
   *
   * Three outcomes, and only one of them touches the owner's text: a clean
   * draft reloads the page, a draft built on the same base takes an append,
   * and anything else leaves the draft alone and fills the conflict shape the
   * editor already shows. A poll that fails clears nothing and records
   * nothing.
   */
  async pollHead(): Promise<HeadOutcome> {
    const page = this.current;
    if (!page) return 'unchanged';
    const token = ++this.headCheckToken;
    let head: PageDetail;
    try {
      head = await getPage(page.id);
    } catch {
      return 'unchanged';
    }
    // The owner moved on, or a newer head/open/save replaced this check.
    if (token !== this.headCheckToken) return 'unchanged';
    const current = this.current;
    if (!current || current.id !== page.id) return 'unchanged';
    if (head.revision <= current.revision) return 'unchanged';
    const author = await this.describeHeadAuthor(page.id);
    // The draft, page, save or conflict state may have moved while the
    // author lookup was in flight; never apply the older head over it.
    if (token !== this.headCheckToken) return 'unchanged';
    const latest = this.current;
    if (!latest || latest.id !== page.id) return 'unchanged';
    if (head.revision <= latest.revision) return 'unchanged';
    if (!this.dirty) {
      this.current = head;
      this.draftTitle = head.title;
      this.draftBody = head.body_md;
      this.draftBaseBody = head.body_md;
      this.headNotice = author + ' wrote revision ' + head.revision + '.';
      return 'reloaded';
    }
    const merge = mergeAppendedDraft(this.draftBaseBody, head.body_md, this.draftBody);
    if (merge.ok) {
      // The head moves to the new revision, so the next save is guarded by
      // it. The base stays, so a second append can still be merged.
      this.current = { ...latest, ...head };
      this.draftBody = merge.merged;
      this.headNotice = appendedDraftNotice(author, head.revision);
      return 'merged';
    }
    // Anything else keeps the draft exactly as it is.
    this.conflict = { currentRevision: head.revision, currentBodySha256: '', sourceRunId: null };
    this.error = 'This page changed elsewhere. Your draft is still here.';
    return 'conflict';
  }

  /**
   * Who wrote the newest revision of a page, in words.
   *
   * A bot is named by the page's watch list, an agent is the agent, and the
   * owner is the owner. An unreadable history falls back to the agent.
   */
  async describeHeadAuthor(pageId: string): Promise<string> {
    try {
      const revisions = await listPageRevisions(pageId, 1);
      const newest = [...revisions].sort((left, right) => right.revision - left.revision)[0];
      if (!newest) return 'The agent';
      if (newest.author_kind === 'bot' && newest.author_id) {
        const watches = await listPageWatches(pageId);
        const watch = watches.find(item => item.bot_id === newest.author_id);
        return watch?.bot_name || 'A bot';
      }
      if (newest.author_kind === 'agent') return 'The agent';
      if (newest.author_kind === 'owner') return 'You';
      return newest.author_kind;
    } catch {
      return 'The agent';
    }
  }

  async move(id: string, parentId: string | null, expectedRevision?: number): Promise<boolean> {
    const known = this.current?.id === id ? this.current : this.pages.find(item => item.id === id);
    if (!known) return false;
    if (parentId && descendantsOf(this.pages, id).has(parentId)) {
      this.error = 'A page cannot be moved into itself or one of its subpages.';
      return false;
    }
    // The revision that guards the write is the revision of the head that was
    // read, not the one the tree list happened to carry.
    const revision = expectedRevision ?? known.revision;
    try {
      const moved = await updatePage(id, { parent_id: parentId, expected_revision: revision });
      if (this.current?.id === id) this.current = { ...this.current, ...moved };
      await this.loadPages();
      return true;
    } catch (cause) {
      this.error = messageOf(cause, 'The page could not be moved.');
      return false;
    }
  }

  async archive(id: string): Promise<boolean> {
    const removed = descendantsOf(this.pages, id);
    try {
      await archivePageApi(id);
      this.pages = this.pages.filter(page => !removed.has(page.id));
      if (this.current && removed.has(this.current.id)) {
        this.current = null;
        this.draftTitle = '';
        this.draftBody = '';
      }
      await this.loadPages();
      return true;
    } catch (cause) {
      this.error = messageOf(cause, 'The page could not be archived.');
      return false;
    }
  }

  async restore(id: string): Promise<void> {
    try {
      await restorePageApi(id);
      await this.loadPages();
    } catch (cause) {
      this.error = messageOf(cause, 'The page could not be restored.');
    }
  }

  async loadPageChats(pageId = this.current?.id): Promise<void> {
    if (!pageId) return;
    const token = ++this.pageChatLoadToken;
    this.pageChatsPageId = pageId;
    this.pageChats = [];
    this.pageChatsError = '';
    this.loadingPageChats = true;
    try {
      const chats = await listPageChats(pageId);
      if (token === this.pageChatLoadToken && this.current?.id === pageId) this.pageChats = chats;
    } catch (cause) {
      if (token === this.pageChatLoadToken) this.pageChatsError = messageOf(cause, 'Chats for this page could not be loaded.');
    } finally {
      if (token === this.pageChatLoadToken) this.loadingPageChats = false;
    }
  }

  async loadRevisions(): Promise<void> {
    const page = this.current;
    if (!page) return;
    const pageId = page.id;
    const token = this.pageToken;
    const stillCurrent = () => token === this.pageToken && this.current?.id === pageId;
    this.loadingRevisions = true;
    try {
      const revisions = await listPageRevisions(pageId, 50);
      if (stillCurrent()) this.revisions = revisions;
    } catch (cause) {
      if (stillCurrent()) this.error = messageOf(cause, 'Page revisions could not be loaded.');
    } finally {
      if (stillCurrent()) this.loadingRevisions = false;
    }
  }

  async restoreRevision(revision: number): Promise<boolean> {
    if (!this.current) return false;
    try {
      await restorePageRevision(this.current.id, revision, this.current.revision);
      await this.reloadCurrent();
      await this.loadPages();
      return true;
    } catch (cause) {
      this.error = messageOf(cause, 'The revision could not be restored.');
      return false;
    }
  }

  /**
   * Create the server-side page_assets reference only.
   *
   * The reference lands before any Markdown line points at it, so a failed
   * reference never leaves an image line pointing at nothing.
   */
  async createAssetReference(asset: { attachment_id: string; name: string; media_type: string; caption?: string | null }): Promise<PageAsset | null> {
    const page = this.current;
    if (!page) return null;
    const pageId = page.id;
    const token = this.pageToken;
    const stillCurrent = () => token === this.pageToken && this.current?.id === pageId;
    const href = pageAttachmentUrl(asset.attachment_id);
    if (!href) {
      this.error = 'This file has an invalid attachment id and cannot be inserted.';
      return null;
    }
    try {
      const row = await attachPageAsset(pageId, { attachment_id: asset.attachment_id, caption: asset.caption ?? null });
      const savedRow: PageAsset = { ...row, name: asset.name, media_type: asset.media_type };
      if (!stillCurrent()) return savedRow;
      const latest = this.current!;
      if (!latest.assets.some(item => item.attachment_id === savedRow.attachment_id)) {
        this.current = { ...latest, assets: [...latest.assets, savedRow] };
      }
      this.error = '';
      return savedRow;
    } catch (cause) {
      if (stillCurrent()) this.error = messageOf(cause, 'The file could not be inserted.');
      return null;
    }
  }

  async addAssetReference(asset: { attachment_id: string; name: string; media_type: string; caption?: string | null }): Promise<boolean> {
    const page = this.current;
    if (!page) return false;
    const pageId = page.id;
    const token = this.pageToken;
    const stillCurrent = () => token === this.pageToken && this.current?.id === pageId;
    const href = pageAttachmentUrl(asset.attachment_id);
    if (!href) {
      this.error = 'This file has an invalid attachment id and cannot be inserted.';
      return false;
    }
    const savedRow = await this.createAssetReference(asset);
    if (!savedRow || !stillCurrent()) return false;
    const label = markdownLabel(asset.name || 'file');
    const isRaster = /^image\/(?:png|jpeg|gif|webp|avif)$/i.test(asset.media_type);
    const reference = (isRaster ? '![' + label + '](' + href + ')' : '[' + label + '](' + href + ')');
    const separator = this.draftBody.trim() ? '\n\n' : '';
    this.draftBody += separator + reference;
    return true;
  }

  async removeAsset(attachmentId: string): Promise<void> {
    const page = this.current;
    if (!page) return;
    const pageId = page.id;
    const token = this.pageToken;
    const stillCurrent = () => token === this.pageToken && this.current?.id === pageId;
    try {
      await detachPageAsset(pageId, attachmentId);
      if (!stillCurrent()) return;
      const latest = this.current!;
      this.current = { ...latest, assets: latest.assets.filter(asset => asset.attachment_id !== attachmentId) };
    } catch (cause) {
      if (stillCurrent()) this.error = messageOf(cause, 'The file reference could not be removed.');
    }
  }


  async loadLivingData(pageId = this.current?.id): Promise<void> {
    if (!pageId) return;
    this.livingPageId = pageId;
    this.sources = [];
    this.proposals = [];
    this.proposalBaseRevisions = [];
    this.sourcesError = '';
    this.proposalsError = '';
    await Promise.all([this.loadPageSources(pageId), this.loadPageProposals(pageId)]);
  }

  async loadPageSources(pageId = this.current?.id): Promise<void> {
    if (!pageId) return;
    const token = ++this.sourceLoadToken;
    this.loadingSources = true;
    this.sourcesError = '';
    try {
      const sources = await listPageSources(pageId);
      if (token === this.sourceLoadToken && this.current?.id === pageId) this.sources = sources;
    } catch (cause) {
      if (token === this.sourceLoadToken) this.sourcesError = messageOf(cause, 'Page sources could not be loaded.');
    } finally {
      if (token === this.sourceLoadToken) this.loadingSources = false;
    }
  }

  async addPageSource(input: CreatePageSourceInput, context: PageSourceValidationContext): Promise<boolean> {
    const page = this.current;
    if (!page || this.addingSource) return false;
    const validationError = pageSourceValidationError(input, context);
    if (validationError) {
      this.sourcesError = validationError;
      return false;
    }
    this.addingSource = true;
    this.sourcesError = '';
    try {
      const source = await addPageSourceApi(page.id, { ...input, ref: input.ref.trim(), ...(input.label?.trim() ? { label: input.label.trim() } : { label: undefined }) });
      if (this.current?.id === page.id) {
        this.sources = [...this.sources.filter(item => item.kind !== source.kind || item.ref !== source.ref), source];
      }
      return true;
    } catch (cause) {
      this.sourcesError = messageOf(cause, 'The page source could not be added.');
      return false;
    } finally {
      this.addingSource = false;
    }
  }

  async removePageSource(source: Pick<PageSource, 'kind' | 'ref'>): Promise<boolean> {
    const page = this.current;
    if (!page) return false;
    this.sourcesError = '';
    try {
      await removePageSourceApi(page.id, source.kind, source.ref);
      if (this.current?.id === page.id) this.sources = this.sources.filter(item => item.kind !== source.kind || item.ref !== source.ref);
      return true;
    } catch (cause) {
      this.sourcesError = messageOf(cause, 'The page source could not be removed.');
      return false;
    }
  }

  async loadPageProposals(pageId = this.current?.id): Promise<void> {
    if (!pageId) return;
    const token = ++this.proposalLoadToken;
    this.loadingProposals = true;
    this.proposalsError = '';
    try {
      const proposals = await listPageProposals(pageId, 'pending');
      if (token !== this.proposalLoadToken || this.current?.id !== pageId) return;
      this.proposals = proposals.filter(proposal => proposal.status === 'pending');
      const baseRevisions = proposals.length ? await listPageRevisions(pageId, 50) : [];
      if (token !== this.proposalLoadToken || this.current?.id !== pageId) return;
      this.proposalBaseRevisions = baseRevisions;
    } catch (cause) {
      if (token === this.proposalLoadToken) this.proposalsError = messageOf(cause, 'Page proposals could not be loaded.');
    } finally {
      if (token === this.proposalLoadToken) this.loadingProposals = false;
    }
  }

  async applyPageProposal(proposalId: string): Promise<boolean> {
    const page = this.current;
    const proposal = this.proposals.find(item => item.id === proposalId);
    if (!page || !proposal || proposal.status !== 'pending' || proposal.base_revision !== page.revision || this.applyingProposalId) return false;
    this.applyingProposalId = proposalId;
    this.proposalsError = '';
    try {
      const result = await applyPageProposalApi(page.id, proposalId, page.revision);
      // Keep the owner’s open editor and draft untouched; show an explicit reload notice.
      this.appliedProposalRevision = result.revision;
      this.proposals = this.proposals.filter(item => item.id !== proposalId);
      this.proposalBaseRevisions = this.proposalBaseRevisions.filter(item => item.revision !== proposal.base_revision);
      return true;
    } catch (cause) {
      const message = messageOf(cause, 'The proposal could not be applied.');
      this.proposalsError = message;
      if (cause instanceof SpaceApiError && cause.status === 409 && cause.code === 'page_proposal_stale') {
        // Reload so the inbox stops offering a proposal the server just
        // superseded, but keep the refusal visible: loadPageProposals clears the
        // error banner it owns.
        await this.loadPageProposals(page.id);
        if (!this.proposalsError) this.proposalsError = message;
      }
      return false;
    } finally {
      this.applyingProposalId = null;
    }
  }

  async rejectPageProposal(proposalId: string): Promise<boolean> {
    const page = this.current;
    if (!page || this.rejectingProposalId) return false;
    this.rejectingProposalId = proposalId;
    this.proposalsError = '';
    try {
      await rejectPageProposalApi(page.id, proposalId);
      this.proposals = this.proposals.filter(item => item.id !== proposalId);
      return true;
    } catch (cause) {
      this.proposalsError = messageOf(cause, 'The proposal could not be rejected.');
      return false;
    } finally {
      this.rejectingProposalId = null;
    }
  }

  async setAutoApply(enabled: boolean): Promise<boolean> {
    const page = this.current;
    if (!page || this.autoApplyBusy || page.auto_apply === enabled) return false;
    this.autoApplyBusy = true;
    this.error = '';
    try {
      const updated = await updatePage(page.id, { auto_apply: enabled, expected_revision: page.revision });
      if (this.current?.id === page.id) {
        this.current = { ...page, ...updated, title: page.title, body_md: page.body_md };
      }
      this.pages = this.pages.map(item => item.id === page.id
        ? { ...item, auto_apply: updated.auto_apply, revision: updated.revision, updated_at_ms: updated.updated_at_ms }
        : item);
      return true;
    } catch (cause) {
      this.error = messageOf(cause, 'The auto-apply setting could not be changed.');
      return false;
    } finally {
      this.autoApplyBusy = false;
    }
  }

  async exportMarkdown(): Promise<string> {
    if (!this.current) throw new Error('Choose a page to export.');
    return exportPageMarkdown(this.current.id, true);
  }

  /**
   * Drop every page and in-flight result when the signed-in workspace ends.
   *
   * Every token moves, so a late response from the previous workspace cannot
   * paint over the next one's pages, drafts, revisions or flags.
   */
  reset(): void {
    this.loadToken += 1;
    this.pageToken += 1;
    this.sourceLoadToken += 1;
    this.proposalLoadToken += 1;
    this.pageChatLoadToken += 1;
    this.headCheckToken += 1;
    this.openPromise = null;
    this.pages = [];
    this.current = null;
    this.draftTitle = '';
    this.draftBody = '';
    this.draftBaseBody = '';
    this.headNotice = '';
    this.revisions = [];
    this.sources = [];
    this.proposals = [];
    this.proposalBaseRevisions = [];
    this.sourcesError = '';
    this.proposalsError = '';
    this.loadingSources = false;
    this.loadingProposals = false;
    this.addingSource = false;
    this.applyingProposalId = null;
    this.rejectingProposalId = null;
    this.autoApplyBusy = false;
    this.appliedProposalRevision = null;
    this.livingPageId = null;
    this.pageChats = [];
    this.pageChatsPageId = null;
    this.loadingPageChats = false;
    this.pageChatsError = '';
    this.loading = false;
    this.loadingRevisions = false;
    this.saving = false;
    this.error = '';
    this.conflict = null;
    this.checklistNotice = '';
    this.showArchived = false;
    this.expandedPageIds = [];
  }
}

export const spaceState = new SpaceState();
