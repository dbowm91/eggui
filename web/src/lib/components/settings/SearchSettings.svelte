<script lang="ts">
  import { Globe2 } from '@lucide/svelte';
  import type { WebSearchTier } from '../../api';
  import { app } from '../../app-state.svelte';
  import Button from '../ui/Button.svelte';

  function formatHealthTimestamp(value: number | null) {
    if (value === null) return 'Not recorded';
    const date = new Date(value);
    return Number.isNaN(date.getTime()) ? 'Not recorded' : date.toLocaleString();
  }

  let standardDeadline = $state<number | undefined>(app.webSearchStandardDeadline);
  let thoroughDeadline = $state<number | undefined>(app.webSearchThoroughDeadline);
  let deepDeadlineMinutes = $state<number | undefined>(app.deepResearchDeadlineMinutes);
  let resolverDomains = $state(app.webSearchResolverDomains);
  let subagentModel = $state(app.webSearchSubagentModel);
  let subagentMaxGlobal = $state<number | undefined>(app.webSearchSubagentMaxGlobal);
  let subagentMaxPerRun = $state<number | undefined>(app.webSearchSubagentMaxPerRun);

  $effect(() => {
    standardDeadline = app.webSearchStandardDeadline;
  });

  $effect(() => {
    thoroughDeadline = app.webSearchThoroughDeadline;
  });

  $effect(() => {
    deepDeadlineMinutes = app.deepResearchDeadlineMinutes;
  });

  $effect(() => {
    resolverDomains = app.webSearchResolverDomains;
  });

  $effect(() => {
    subagentModel = app.webSearchSubagentModel;
  });

  $effect(() => {
    subagentMaxGlobal = app.webSearchSubagentMaxGlobal;
  });

  $effect(() => {
    subagentMaxPerRun = app.webSearchSubagentMaxPerRun;
  });

  async function changeWebSearchTier(event: Event) {
    const select = event.currentTarget as HTMLSelectElement;
    await app.setWebSearchMaxTier(select.value as WebSearchTier);
    select.value = app.webSearchMaxTier;
  }

  function saveWebSearchDeadlines(event: SubmitEvent) {
    event.preventDefault();
    void app.setWebSearchDeadlines(Number(standardDeadline), Number(thoroughDeadline));
  }

  function saveDeepResearchDeadline(event: SubmitEvent) {
    event.preventDefault();
    void app.setDeepResearchDeadline(Number(deepDeadlineMinutes));
  }

  function saveResolverDomains(event: SubmitEvent) {
    event.preventDefault();
    void app.setWebSearchResolverDomains(resolverDomains);
  }

  function saveSubagentModel(event: SubmitEvent) {
    event.preventDefault();
    void app.setWebSearchSubagentModel(subagentModel);
  }

  function saveSubagentConcurrency(event: SubmitEvent) {
    event.preventDefault();
    void app.setWebSearchConcurrency(Number(subagentMaxGlobal), Number(subagentMaxPerRun));
  }

</script>

<div class="search-settings-grid">
  <section class="card settings-section" aria-labelledby="search-web-title">
    <h2 id="search-web-title">Web search</h2>
        <p>Model capabilities available across conversations.</p>
        <div class="settings-row" id="settings-row-search-web-enabled">
          <div class="settings-row-label">
            <h3>Web search in chats</h3>
            <p>On by default. Models receive Eggsearch's <code>web_search</code> and <code>web_fetch</code> tools when Eggsearch is ready, plus <code>knowledge_brief</code> on Eggsearch 0.4.5 and later. Turn this off to withdraw those tools from every chat; the Sources panel still offers explicit search and fetch.</p>
          </div>
          <label class="check-row">
            <input
              type="checkbox"
              aria-label="Web search in chats"
              checked={app.webSearchEnabled}
              disabled={app.webSearchSettingBusy}
              onchange={(event) => void app.setWebSearchEnabled(event)}
            />
            <span>{app.webSearchEnabled ? 'On' : 'Off'}</span>
          </label>
        </div>
        <p class="hint"><Globe2 class="icon-sm" aria-hidden="true" /> {app.eggsearchMessage}</p>
        {#if app.eggsearchConfigured && app.eggsearchEndpoint}
          <p class="hint">Endpoint: <code>{app.eggsearchEndpoint}</code></p>
          <Button variant="ghost" size="sm" onclick={() => void app.refreshEggsearchStatus()} disabled={app.eggsearchBusy}>
            {app.eggsearchBusy ? 'Checking…' : 'Check again'}
          </Button>
        {/if}

          <div class="settings-row" id="settings-row-search-tier">
            <div class="settings-row-label">
              <h3 id="research-depth-title">Research depth</h3>
              <p id="research-depth-help">
                Regular chat search starts automatically and may extend itself to Thorough for multi-step questions.
                Deep research remains a separate mode you start explicitly; there is no tier picker in the composer.
              </p>
            </div>
            <label class="field research-depth-select">
              <span>Maximum search tier</span>
              <select
                class="select"
                value={app.webSearchMaxTier}
                disabled={app.webSearchAdvancedBusy}
                aria-describedby="research-depth-help"
                onchange={(event) => void changeWebSearchTier(event)}
              >
                <option value="thorough">Thorough allowed</option>
                <option value="standard">Standard only</option>
              </select>
            </label>
          </div>
  </section>

  <section class="card settings-section" aria-labelledby="search-behaviour-title">
    <h2 id="search-behaviour-title">Search behaviour</h2>
        <div class="settings-subsection" aria-labelledby="eggsearch-health-title">
          <h3 id="eggsearch-health-title">Eggsearch health</h3>
          <p class="hint">
            Readiness: <strong>{app.eggsearchReadiness}</strong> · Last probe: {formatHealthTimestamp(app.eggsearchLastProbeMs)}
            {#if app.eggsearchCacheAgeMs !== null} · Last success {Math.floor(app.eggsearchCacheAgeMs / 1000)} seconds ago{/if}
          </p>
          {#if app.eggsearchLastOkAtMs !== null}
            <p class="hint">Last successful probe: {formatHealthTimestamp(app.eggsearchLastOkAtMs)}</p>
          {/if}
          {#if app.eggsearchLastError}
            <p class="hint">Last readiness error: {app.eggsearchLastError}</p>
          {/if}
          {#if app.eggsearchProviderStatusError}
            <p class="hint">Provider health: {app.eggsearchProviderStatusError}</p>
          {:else if app.eggsearchProviders.length}
            <div class="provider-health-list" aria-label="Eggsearch provider health">
              {#each app.eggsearchProviders as provider (provider.id)}
                <div class="settings-row" id={'settings-row-search-provider-' + provider.id}>
                  <div class="settings-row-label">
                    <h4>{provider.id} · {provider.status}</h4>
                    <p>{provider.consecutive_failures} consecutive failures</p>
                    {#if provider.recent_failure_class || provider.recent_failure_message}
                      <p>Recent failure: {provider.recent_failure_class ?? 'unknown'}{provider.recent_failure_message ? ` · ${provider.recent_failure_message}` : ''}</p>
                    {/if}
                  </div>
                </div>
              {/each}
            </div>
          {:else}
            <p class="hint">No provider health rows were returned.</p>
          {/if}
        </div>

        <div class="settings-row" id="settings-row-search-fallback">
          <div class="settings-row-label">
            <h3>Weak evidence fallback</h3>
            <p>When no stronger cards remain, include at most three blocklist-checked weak cards labelled with their quality. They are untrusted evidence; answers should be qualified, not presented as conclusive.</p>
          </div>
          <label class="check-row">
            <input
              type="checkbox"
              aria-label="Weak evidence fallback"
              checked={app.webSearchDegradedFallback}
              disabled={app.webSearchRecoveryBusy !== ''}
              onchange={(event) => void app.setWebSearchRecoverySetting('web_search_degraded_fallback', event)}
            />
            <span>{app.webSearchDegradedFallback ? 'On' : 'Off'}</span>
          </label>
        </div>

        <div class="settings-row" id="settings-row-search-unlisted-fetch">
          <div class="settings-row-label">
            <h3>Bounded unlisted fetch</h3>
            <p>Allow at most two public HTTP(S) URLs per run outside its search results. Scheme, host, private-address and redirect checks still apply.</p>
          </div>
          <label class="check-row">
            <input
              type="checkbox"
              aria-label="Allow unlisted public fetch"
              checked={app.webSearchAllowUnlistedFetch}
              disabled={app.webSearchRecoveryBusy !== ''}
              onchange={(event) => void app.setWebSearchRecoverySetting('web_search_allow_unlisted_fetch', event)}
            />
            <span>{app.webSearchAllowUnlistedFetch ? 'On' : 'Off'}</span>
          </label>
        </div>

<form class="deadline-controls" onsubmit={saveWebSearchDeadlines}>
            <label class="field">
              <span>Standard deadline (seconds)</span>
              <input
                class="input"
                type="number"
                min="60"
                max="600"
                step="1"
                inputmode="numeric"
                bind:value={standardDeadline}
                disabled={app.webSearchAdvancedBusy}
                aria-describedby="research-deadline-help"
              />
            </label>
            <label class="field">
              <span>Thorough deadline (seconds)</span>
              <input
                class="input"
                type="number"
                min="300"
                max="1200"
                step="1"
                inputmode="numeric"
                bind:value={thoroughDeadline}
                disabled={app.webSearchAdvancedBusy}
                aria-describedby="research-deadline-help"
              />
            </label>
            <Button variant="secondary" type="submit" disabled={app.webSearchAdvancedBusy}>
              {app.webSearchAdvancedBusy ? 'Saving…' : 'Save deadlines'}
            </Button>
          </form>
          <p class="hint research-depth-note" id="research-deadline-help">
            Deadlines are wall-clock seconds for one regular-search run. Standard accepts 60–600; Thorough accepts
            300–1200. Values must be whole seconds.
          </p>

          <form class="deadline-controls" onsubmit={saveResolverDomains}>
            <label class="field resolver-domains-field">
              <span>Extra resolver domains (optional)</span>
              <input
                class="input"
                type="text"
                maxlength="4000"
                placeholder="example.com, docs.example.com"
                bind:value={resolverDomains}
                disabled={app.webSearchAdvancedBusy}
                aria-describedby="resolver-domains-help"
              />
            </label>
            <Button variant="secondary" type="submit" disabled={app.webSearchAdvancedBusy}>
              {app.webSearchAdvancedBusy ? 'Saving…' : 'Save domains'}
            </Button>
          </form>
          <p class="hint research-depth-note" id="resolver-domains-help">
            Comma-separated hostnames. The curated allowlist (GitHub, GitLab, Codeberg, crates.io, docs.rs, PyPI,
            npm, Wikipedia, arXiv, DOI/Crossref) always applies; these hosts only extend which registry-derived
            URLs can become resolver evidence. Maximum 32 hosts.
          </p>

          
  </section>

  <section class="card settings-section" aria-labelledby="research-deadline-card-title">
    <h2 id="research-deadline-card-title">Research depth</h2>
<form class="deadline-controls" onsubmit={saveDeepResearchDeadline}>
            <label class="field">
              <span>Deep research deadline (minutes)</span>
              <input
                class="input"
                type="number"
                min="10"
                max="60"
                step="1"
                inputmode="numeric"
                bind:value={deepDeadlineMinutes}
                disabled={app.deepResearchDeadlineBusy}
                aria-describedby="deep-research-deadline-help"
              />
            </label>
            <Button variant="secondary" type="submit" disabled={app.deepResearchDeadlineBusy}>
              {app.deepResearchDeadlineBusy ? 'Saving…' : 'Save deep deadline'}
            </Button>
          </form>
          <p class="hint research-depth-note" id="deep-research-deadline-help">
            The explicit deep-research wall clock accepts 10–60 minutes (default 20). A run stops discovery, writing,
            and verification at its stage deadlines and delivers the report it has, marked draft when the audit fails.
            Deep runs can take 10–20+ minutes.
          </p>

          
  </section>

  <section class="card settings-section" aria-labelledby="search-subagent-title">
<div class="settings-subsection subagent-settings" aria-labelledby="search-subagent-title">
            <div class="settings-row" id="settings-row-search-subagent">
              <div class="settings-row-label">
                <h3 id="search-subagent-title">Search subagent</h3>
                <p id="search-subagent-help">
                  A bounded retrieval worker for multi-step questions. It returns a cited evidence bundle and
                  cannot spawn other workers, run code, or touch this workspace. It uses this chat's model by
                  default.
                </p>
              </div>
              <label class="check-row">
                <input
                  type="checkbox"
                  aria-label="Search subagent"
                  checked={app.webSearchSubagentEnabled}
                  disabled={app.webSearchSubagentBusy}
                  onchange={(event) => void app.setWebSearchSubagentEnabled((event.currentTarget as HTMLInputElement).checked)}
                />
                <span>{app.webSearchSubagentEnabled ? 'On' : 'Off'}</span>
              </label>
            </div>

            <form class="subagent-model-controls" onsubmit={saveSubagentModel}>
              <label class="field">
                <span>Subagent model (optional)</span>
                <input
                  class="input"
                  type="text"
                  maxlength="300"
                  placeholder="same as this chat's model"
                  bind:value={subagentModel}
                  disabled={app.webSearchSubagentBusy}
                  aria-describedby="search-subagent-help"
                />
              </label>
              <Button variant="secondary" type="submit" disabled={app.webSearchSubagentBusy}>
                {app.webSearchSubagentBusy ? 'Saving…' : 'Save'}
              </Button>
            </form>
            <p class="hint subagent-note">
              Leave the model blank to use this chat's model. A value may be a model ID, or
              <code>connection:model</code> to use another configured connection.
            </p>

            <form class="subagent-concurrency-controls" onsubmit={saveSubagentConcurrency}>
              <label class="field">
                <span>Max workers globally</span>
                <input
                  class="input"
                  type="number"
                  min="1"
                  max="20"
                  step="1"
                  inputmode="numeric"
                  bind:value={subagentMaxGlobal}
                  disabled={app.webSearchSubagentBusy}
                  aria-describedby="search-concurrency-help"
                />
              </label>
              <label class="field">
                <span>Max workers per run</span>
                <input
                  class="input"
                  type="number"
                  min="1"
                  max="5"
                  step="1"
                  inputmode="numeric"
                  bind:value={subagentMaxPerRun}
                  disabled={app.webSearchSubagentBusy}
                  aria-describedby="search-concurrency-help"
                />
              </label>
              <Button variant="secondary" type="submit" disabled={app.webSearchSubagentBusy}>
                {app.webSearchSubagentBusy ? 'Saving…' : 'Save concurrency'}
              </Button>
            </form>
            <p class="hint subagent-note" id="search-concurrency-help">
              Currently {app.webSearchSubagentMaxGlobal} globally and {app.webSearchSubagentMaxPerRun} per run.
              Bounds: 1–20 global, 1–5 per run; values must be whole numbers.
              These limits bound parallel search workers. Regular chat still escalates automatically, and
              deep research remains a separate mode.
            </p>
          </div>
  </section>
</div>

<style>
  .search-settings-grid {
    display: grid;
    gap: 12px;
    min-width: 0;
  }

  .research-depth-select {
    min-width: 210px;
  }

  .deadline-controls {
    display: flex;
    align-items: flex-end;
    gap: 10px;
    flex-wrap: wrap;
    margin-top: 12px;
  }

  .deadline-controls .field {
    min-width: 190px;
    flex: 1;
  }

  .resolver-domains-field {
    min-width: 320px;
  }

  .research-depth-note {
    margin: 8px 0 0;
  }

  .subagent-settings {
    margin-top: 18px;
  }

  .subagent-model-controls,
  .subagent-concurrency-controls {
    display: flex;
    align-items: flex-end;
    gap: 10px;
    flex-wrap: wrap;
    margin-top: 10px;
  }

  .subagent-model-controls .field {
    flex: 1;
    min-width: 240px;
  }

  .subagent-concurrency-controls .field {
    min-width: 170px;
    flex: 1;
  }

  .subagent-note {
    margin: 8px 0 0;
  }

</style>
