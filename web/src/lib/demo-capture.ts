import { ApiRequestError, type AgentPlaybook } from './api';

export interface CapturePlaybookDraftRequest {
  viewer_agent_id: string;
}

export interface CaptureOmission {
  code: string;
  count: number;
}

export interface CapturePreview {
  steps_captured: number;
  omitted_argument_bytes: number;
  detected_redactions: number;
  result_metadata_available: boolean;
}

export interface CaptureAdmissionPreview {
  evaluated: boolean;
  admitted: boolean;
  reason: string;
}

export interface CapturePlaybookDraftResponse {
  run_id: string;
  agent_id: string;
  draft_id: string;
  playbook: AgentPlaybook;
  reused: boolean;
  preview: CapturePreview;
  admission: CaptureAdmissionPreview;
  omissions: CaptureOmission[];
}

/** One line describing what the capture saw, for the panel preview. */
export function captureSummary(result: CapturePlaybookDraftResponse): string {
  const preview = result.preview;
  const outcome = result.reused ? 'Existing draft reused' : 'Draft saved';
  return (
    outcome +
    ' \u00b7 ' + preview.steps_captured + ' steps \u00b7 ' +
    preview.omitted_argument_bytes + ' argument bytes withheld \u00b7 ' +
    preview.detected_redactions + ' credential-shaped argument(s) detected'
  );
}

/** The admission outcome in one line, with the reason the server gave. */
export function captureAdmissionSummary(result: CapturePlaybookDraftResponse): string {
  const admission = result.admission;
  const verdict = !admission.evaluated
    ? 'was not evaluated'
    : admission.admitted
      ? 'admitted'
      : 'did not admit';
  return 'Admission ' + verdict + ': ' + admission.reason;
}

/** The named omissions, one per line, in the order the server sent them. */
export function captureOmissionLabels(result: CapturePlaybookDraftResponse): string[] {
  return result.omissions.map(omission => omission.code.split('_').join(' ') + ' \u00b7 ' + omission.count);
}

/** Save one owner-selected completed run as a playbook draft. */
export async function captureRunPlaybookDraft(
  runId: string,
  viewerAgentId: string
): Promise<CapturePlaybookDraftResponse> {
  const body: CapturePlaybookDraftRequest = { viewer_agent_id: viewerAgentId };
  const response = await fetch(
    '/api/v1/runs/' + encodeURIComponent(runId) + '/playbook-draft',
    {
      method: 'POST',
      headers: { Accept: 'application/json', 'Content-Type': 'application/json' },
      body: JSON.stringify(body)
    }
  );
  if (!response.ok) {
    let code = 'capture_failed';
    let message = 'The run could not be captured (' + response.status + ').';
    try {
      const payload = await response.json() as { code?: unknown; message?: unknown };
      if (typeof payload.code === 'string') code = payload.code;
      if (typeof payload.message === 'string') message = payload.message;
    } catch { /* Keep the bounded status fallback. */ }
    throw new ApiRequestError(response.status, code, message);
  }
  return response.json() as Promise<CapturePlaybookDraftResponse>;
}
