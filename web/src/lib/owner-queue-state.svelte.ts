import {
  agentTree,
  answerAgentQuestion as sendRootAnswer,
  answerQuestion as sendQuestionAnswer,
  createAgentGrant,
  editMemoryQuarantine,
  memoryQuarantine,
  ownerQueue,
  promoteMemoryQuarantine,
  rejectMemoryQuarantine,
  waiveTaskItem,
  type AgentTreeNode,
  type MemoryQuarantineItem,
  type OwnerQueueItem,
  type QuestionAnswer
} from './api';
import { ownerAttentionCount, queueDecisionRows, type RootQueueRow } from './agents-console-utils';

function missingRoute(error: unknown): boolean {
  if (!(error instanceof Error)) return false;
  const detail = error as Error & { status?: number; code?: string };
  return detail.status === 404 || detail.code === 'not_found' || /\b404\b/.test(detail.message);
}

class OwnerQueueState {
  rows = $state<RootQueueRow[]>([]);
  roots = $state<AgentTreeNode[]>([]);
  quarantine = $state<MemoryQuarantineItem[]>([]);
  loading = $state(false);
  quarantineLoading = $state(false);
  error = $state('');
  quarantineError = $state('');
  unavailable = $state(false);
  quarantineUnavailable = $state(false);
  get attentionCount(): number { return ownerAttentionCount(this.rows); }
  private references = 0;
  private timer: ReturnType<typeof setInterval> | null = null;
  private inFlight: Promise<void> | null = null;
  private readonly refreshMs = 60_000;

  attach(): () => void {
    this.references += 1;
    if (this.references === 1 && typeof window !== 'undefined') {
      window.addEventListener('focus', this.onFocus);
      document.addEventListener('visibilitychange', this.onVisibilityChange);
      void this.refresh();
      this.syncTimer();
    }
    let attached = true;
    return () => {
      if (!attached) return;
      attached = false;
      this.references = Math.max(0, this.references - 1);
      if (this.references === 0) this.detachListeners();
    };
  }

  async refresh(): Promise<void> {
    if (this.inFlight) return this.inFlight;
    this.loading = true;
    this.error = '';
    this.unavailable = false;
    const work = (async () => {
      try {
        const roots = await agentTree();
        const grouped = await Promise.all(roots.map(async root =>
          (await ownerQueue(root.id)).map(item => ({ rootAgentId: root.id, item }))
        ));
        this.roots = roots;
        this.rows = queueDecisionRows(grouped.flat());
      } catch (cause) {
        if (missingRoute(cause)) {
          this.unavailable = true;
          this.error = 'Owner queue is not available yet.';
        } else {
          this.error = cause instanceof Error ? cause.message : 'The owner queue could not be loaded.';
        }
      } finally {
        this.loading = false;
        this.inFlight = null;
      }
    })();
    this.inFlight = work;
    return work;
  }

  async loadQuarantine(): Promise<void> {
    this.quarantineLoading = true;
    this.quarantineError = '';
    this.quarantineUnavailable = false;
    try {
      this.quarantine = await memoryQuarantine();
    } catch (cause) {
      if (missingRoute(cause)) {
        this.quarantineUnavailable = true;
        this.quarantineError = 'Quarantined memory review is not available yet.';
      } else {
        this.quarantineError = cause instanceof Error ? cause.message : 'Quarantined memory could not be loaded.';
      }
    } finally {
      this.quarantineLoading = false;
    }
  }

  async waive(itemId: string): Promise<void> {
    await waiveTaskItem(itemId, 'Owner waived from the console queue.');
    await this.refresh();
  }

  /** A root agent question is free text in the agent message log, so the
   * console answers it directly instead of through the structured question set. */
  async answerRootQuestion(rootAgentId: string, messageId: string, answer: string): Promise<void> {
    await sendRootAnswer(rootAgentId, messageId, answer);
    await this.refresh();
  }

  async answer(questionId: string, answers: QuestionAnswer[]): Promise<void> {
    await sendQuestionAnswer(questionId, answers);
    await this.refresh();
  }

  async promote(id: string, expectedUpdatedAtMs: number): Promise<void> {
    await promoteMemoryQuarantine(id, expectedUpdatedAtMs);
    await this.loadQuarantine();
    await this.refresh();
  }

  async reject(id: string, reason: string): Promise<void> {
    await rejectMemoryQuarantine(id, reason);
    await this.loadQuarantine();
    await this.refresh();
  }

  async editQuarantine(id: string, title: string, content: string): Promise<void> {
    await editMemoryQuarantine(id, { title, content });
    await this.loadQuarantine();
  }

  reset(): void {
    this.rows = [];
    this.roots = [];
    this.quarantine = [];
    this.loading = false;
    this.quarantineLoading = false;
    this.error = '';
    this.quarantineError = '';
    this.unavailable = false;
    this.quarantineUnavailable = false;
  }

  private onFocus = () => { if (document.visibilityState === 'visible') void this.refresh(); };
  private onVisibilityChange = () => {
    this.syncTimer();
    if (document.visibilityState === 'visible') void this.refresh();
  };

  private syncTimer(): void {
    const visible = typeof document !== 'undefined' && document.visibilityState === 'visible';
    if (this.references > 0 && visible && this.timer === null) {
      this.timer = setInterval(() => {
        if (document.visibilityState === 'visible') void this.refresh();
      }, this.refreshMs);
    } else if ((!visible || this.references === 0) && this.timer !== null) {
      clearInterval(this.timer);
      this.timer = null;
    }
  }

  private detachListeners(): void {
    if (typeof window !== 'undefined') {
      window.removeEventListener('focus', this.onFocus);
      document.removeEventListener('visibilitychange', this.onVisibilityChange);
    }
    if (this.timer !== null) clearInterval(this.timer);
    this.timer = null;
  }
}

export const ownerQueueState = new OwnerQueueState();
