export interface WorkItemResultProjection {
  item_id: string;
  state: string;
  verification: string;
  omitted_count: number;
  summary: string;
  claims: string[];
  artifacts: string[];
  evidence: string[];
  open_questions: string[];
}

export interface OwnerWorkItemRow {
  id: string;
  title: string;
  goal_summary: string;
  group_id: string;
  group_name: string;
  group_lead_agent_id: string;
  group_lead_agent_name: string;
  assignee_agent_id: string | null;
  assignee_name: string | null;
  state: string;
  budget_spent_tokens: number;
  budget_remaining_tokens: number;
  deadline_ms: number | null;
  verification: string;
  result_summary: string | null;
  result_claim_count: number;
  result_artifact_count: number;
  result_evidence_count: number;
  artifact_library_asset_id: string | null;
  artifact_attachment_id: string | null;
  artifact_coding_artifact_id: string | null;
  open_question_count: number;
  result_projection: WorkItemResultProjection | null;
  updated_at_ms: number;
}

export interface OwnerWorkItemsQuery {
  state?: string;
  assignee?: string;
  group?: string;
  verification?: string;
  cursor?: string;
  limit?: number;
}

export interface OwnerWorkItemsResponse {
  items: OwnerWorkItemRow[];
  next_cursor: string | null;
}

interface ApiErrorBody {
  code?: unknown;
  message?: unknown;
}

/** Read one bounded page from the owner work-item route. */
export async function listOwnerWorkItems(
  query: OwnerWorkItemsQuery = {},
  signal?: AbortSignal
): Promise<OwnerWorkItemsResponse> {
  const params = new URLSearchParams();
  if (query.state) params.set('state', query.state);
  if (query.assignee) params.set('assignee', query.assignee);
  if (query.group) params.set('group', query.group);
  if (query.verification) params.set('verification', query.verification);
  if (query.cursor) params.set('cursor', query.cursor);
  if (query.limit !== undefined) params.set('limit', String(query.limit));
  const suffix = params.toString();
  const response = await fetch('/api/v1/work-items' + (suffix ? '?' + suffix : ''), {
    headers: { Accept: 'application/json' },
    signal
  });
  if (!response.ok) {
    let message = 'Work-item list failed (' + response.status + ').';
    try {
      const body = await response.json() as ApiErrorBody;
      if (typeof body.message === 'string' && body.message) message = body.message;
    } catch { /* Keep the bounded status message. */ }
    throw new Error(message);
  }
  return response.json() as Promise<OwnerWorkItemsResponse>;
}

/** Verify a work item through the existing verification route. */
export async function verifyWorkItem(
  itemId: string,
  rootAgentId: string,
  decision: 'verified' | 'rejected',
  notes = ''
): Promise<void> {
  const response = await fetch('/api/v1/task-items/' + encodeURIComponent(itemId) + '/verify', {
    method: 'POST',
    headers: { Accept: 'application/json', 'Content-Type': 'application/json' },
    body: JSON.stringify({ root_agent_id: rootAgentId, decision, notes })
  });
  if (!response.ok) {
    let message = 'Verification failed (' + response.status + ').';
    try {
      const body = await response.json() as ApiErrorBody;
      if (typeof body.message === 'string' && body.message) message = body.message;
    } catch { /* Keep the bounded status message. */ }
    throw new Error(message);
  }
}

/** Cancel a work item through the existing item patch route. */
export async function cancelWorkItem(itemId: string): Promise<void> {
  const response = await fetch('/api/v1/task-items/' + encodeURIComponent(itemId), {
    method: 'PATCH',
    headers: { Accept: 'application/json', 'Content-Type': 'application/json' },
    body: JSON.stringify({ state: 'cancelled' })
  });
  if (!response.ok) {
    let message = 'Cancellation failed (' + response.status + ').';
    try {
      const body = await response.json() as ApiErrorBody;
      if (typeof body.message === 'string' && body.message) message = body.message;
    } catch { /* Keep the bounded status message. */ }
    throw new Error(message);
  }
}
