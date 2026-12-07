import { describe, expect, it } from 'vitest';
import {
  captureAdmissionSummary,
  captureOmissionLabels,
  captureSummary,
  type CapturePlaybookDraftResponse
} from './demo-capture';

function response(overrides: Partial<CapturePlaybookDraftResponse> = {}): CapturePlaybookDraftResponse {
  return {
    run_id: 'run-1',
    agent_id: 'agent-1',
    draft_id: 'draft-1',
    playbook: {} as CapturePlaybookDraftResponse['playbook'],
    reused: false,
    preview: {
      steps_captured: 4,
      omitted_argument_bytes: 128,
      detected_redactions: 1,
      result_metadata_available: false
    },
    admission: { evaluated: true, admitted: false, reason: 'The evidence is missing.' },
    omissions: [{ code: 'argument_values_omitted', count: 3 }],
    ...overrides
  };
}

describe('demonstration capture', () => {
  it('summarises the capture with the step count and the withheld bytes', () => {
    expect(captureSummary(response())).toBe(
      'Draft saved \u00b7 4 steps \u00b7 128 argument bytes withheld \u00b7 1 credential-shaped argument(s) detected'
    );
  });

  it('says when the capture reused the existing draft', () => {
    expect(captureSummary(response({ reused: true }))).toContain('Existing draft reused');
  });

  it('names the admission outcome and the reason the server gave', () => {
    expect(captureAdmissionSummary(response())).toBe(
      'Admission did not admit: The evidence is missing.'
    );
    expect(
      captureAdmissionSummary(
        response({ admission: { evaluated: false, admitted: false, reason: 'Not evaluated.' } })
      )
    ).toBe('Admission was not evaluated: Not evaluated.');
  });

  it('lists every named omission the server reported', () => {
    expect(
      captureOmissionLabels(
        response({
          omissions: [
            { code: 'argument_values_omitted', count: 3 },
            { code: 'step_limit', count: 8 }
          ]
        })
      )
    ).toEqual(['argument values omitted \u00b7 3', 'step limit \u00b7 8']);
  });
});
