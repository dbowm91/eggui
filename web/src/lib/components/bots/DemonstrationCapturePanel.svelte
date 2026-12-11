<script lang="ts">
  import Button from '../ui/Button.svelte';
  import {
    captureAdmissionSummary,
    captureOmissionLabels,
    captureRunPlaybookDraft,
    captureSummary,
    type CapturePlaybookDraftResponse
  } from '../../demo-capture';

  type Props = {
    runId: string | null;
    viewerAgentId: string | null;
  };

  let { runId, viewerAgentId }: Props = $props();
  let busy = $state(false);
  let error = $state('');
  let result = $state<CapturePlaybookDraftResponse | null>(null);

  const selectedRunId = $derived(runId?.trim() ?? '');
  const ownerRootAgentId = $derived(viewerAgentId?.trim() ?? '');
  const canCapture = $derived(Boolean(selectedRunId && ownerRootAgentId) && !busy);

  async function capture() {
    if (!canCapture) return;
    busy = true;
    error = '';
    result = null;
    try {
      result = await captureRunPlaybookDraft(selectedRunId, ownerRootAgentId);
    } catch (cause) {
      error = cause instanceof Error ? cause.message : 'The run could not be captured.';
    } finally {
      busy = false;
    }
  }
</script>

<section class="demonstration-capture" aria-label="Demonstration capture">
  <div class="capture-head">
    <div>
      <h4>Demonstration capture</h4>
      <p class="hint">Save a completed run as an inactive playbook draft. Capture never admits or activates it.</p>
    </div>
    <Button
      variant="secondary"
      size="sm"
      label="Save selected run as a playbook draft"
      disabled={!canCapture}
      onclick={() => void capture()}
    >
      {busy ? 'Saving…' : 'Save as draft'}
    </Button>
  </div>

  {#if !selectedRunId}
    <p class="hint">Select a completed run to enable capture.</p>
  {:else if !ownerRootAgentId}
    <p class="hint">The owner root agent is required to authorize capture.</p>
  {/if}
  {#if error}
    <p class="error-text" role="alert">{error}</p>
  {/if}
  {#if result}
    <div class="capture-result" role="status" aria-live="polite">
      <p class="capture-outcome">
        {captureSummary(result)} · {result.draft_id}
      </p>
      <p class="hint">
        Tool result metadata {result.preview.result_metadata_available ? 'is available' : 'is unavailable'}.
      </p>
      <p class="hint">{captureAdmissionSummary(result)}</p>
      {#if result.omissions.length}
        <ul class="capture-omissions" aria-label="Capture omissions">
          {#each captureOmissionLabels(result) as omission, index (index + ':' + omission)}
            <li>{omission}</li>
          {/each}
        </ul>
      {/if}
    </div>
  {/if}
</section>

<style>
  .demonstration-capture {
    display: grid;
    gap: 6px;
    min-width: 0;
    border-top: 1px solid var(--border);
    padding-top: 8px;
  }

  .capture-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .capture-head h4,
  .capture-head p,
  .capture-result p {
    margin: 0;
  }

  .capture-head h4 {
    font-size: var(--fs-md);
    font-weight: 650;
  }

  .capture-head .hint,
  .capture-result .hint {
    margin-top: 3px;
  }

  .capture-outcome {
    font-size: var(--fs-md);
    font-weight: 650;
    overflow-wrap: anywhere;
  }

  .capture-omissions {
    display: grid;
    gap: 2px;
    margin: 4px 0 0;
    padding-left: 18px;
    color: var(--muted);
    font-size: var(--fs-md);
  }
</style>
