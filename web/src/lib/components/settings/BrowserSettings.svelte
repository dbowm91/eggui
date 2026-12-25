<script lang="ts">
  import { Globe2, RotateCcw } from '@lucide/svelte';
  import { app } from '../../app-state.svelte';
  import { confirmDialog } from '../../confirm.svelte';
  import Button from '../ui/Button.svelte';

  // The browser master switch and its launch choices. Every
  // value is off by default; the dedicated profile is separate from the
  // owner's own browser profile and is the only durable credential here.
  let hostsText = $state('');
  let hostsError = $state('');
  let hostsDirty = $state(false);
  let syncedHosts = $state('');

  $effect(() => {
    const next = app.browserAllowedHosts.join('\n');
    if (!hostsDirty && next !== syncedHosts) {
      hostsText = next;
      syncedHosts = next;
    }
  });

  /** Mirrors the server's parser: `host` or `host:port`, nothing else. */
  function normalizeHosts(value: string): { entries: string[]; error: string } {
    const entries: string[] = [];
    for (const raw of value.split(/[\n,]/)) {
      const entry = raw.trim().toLowerCase();
      if (!entry) continue;
      if (entry.length > 253 || entry.includes('://') || entry.includes('/') || entry.includes(' ')) {
        return { entries: [], error: `${entry} is not a host or host:port.` };
      }
      const withoutPort = entry.startsWith('[')
        ? entry.slice(0, entry.indexOf(']') + 1)
        : entry.replace(/:\d+$/, '');
      const port = entry.slice(withoutPort.length);
      if (port && !/^:\d{1,5}$/.test(port)) {
        return { entries: [], error: `${entry} has an invalid port.` };
      }
      entries.push(entry);
    }
    if (entries.length > 100) {
      return { entries: [], error: 'At most 100 hosts can be allowlisted.' };
    }
    return { entries, error: '' };
  }

  async function saveHosts(event: SubmitEvent) {
    event.preventDefault();
    const parsed = normalizeHosts(hostsText);
    hostsError = parsed.error;
    if (parsed.error) return;
    hostsDirty = true;
    await app.setBrowserAllowedHosts(parsed.entries);
    const saved = app.browserAllowedHosts;
    if (saved.length === parsed.entries.length && saved.every((entry, index) => entry === parsed.entries[index])) {
      hostsDirty = false;
      hostsText = saved.join('\n');
      syncedHosts = hostsText;
    }
  }

  async function resetProfile() {
    const confirmed = await confirmDialog.ask({
      title: 'Reset the browser profile?',
      message:
        'This deletes the dedicated browser profile, including its cookies and logins. The owner\'s own browser profile is not touched.',
      confirmLabel: 'Reset profile',
      danger: true
    });
    if (!confirmed) return;
    await app.resetBrowserProfile();
  }
</script>

<div class="browser-settings">
  <div class="settings-row" id="settings-row-browser-tools">
    <div class="settings-row-label">
      <h3>Browser tools</h3>
      <p>
        Off by default. Nine tools drive a real, owner-installed Chrome-family browser so a page that needs JavaScript,
        a click or a login can be used. Ordinary chat only: deep research, scheduled runs and bots never receive them.
        The browser uses its own profile under the app data directory, never your default Chrome profile.
      </p>
      {#if app.browserInstalled}
        <p class="hint"><Globe2 class="icon-sm" aria-hidden="true" /> Using {app.browserInstalled}.</p>
      {:else}
        <p class="hint">No supported browser was found. Install Chrome, Chromium, Edge or Brave.</p>
      {/if}
    </div>
    <label class="check-row">
      <input
        type="checkbox"
        aria-label="Browser tools"
        checked={app.browserEnabled}
        disabled={app.browserSettingBusy}
        onchange={(event) => void app.setBrowserEnabled(event)}
      />
      <span>{app.browserEnabled ? 'On' : 'Off'}</span>
    </label>
  </div>

  <div class="settings-row" id="settings-row-browser-visible-window">
    <div class="settings-row-label">
      <h3>Visible window</h3>
      <p>
        Off by default: the browser runs headless. Turn this on to watch a run, fill a password field yourself, or clear
        a prompt no automation can answer. Credentials are never typed by the model either way.
      </p>
    </div>
    <label class="check-row">
      <input
        type="checkbox"
        aria-label="Headed browser"
        checked={app.browserHeaded}
        disabled={app.browserSettingBusy}
        onchange={(event) => void app.setBrowserHeaded(event)}
      />
      <span>{app.browserHeaded ? 'On' : 'Off'}</span>
    </label>
  </div>

  <div class="settings-row" id="settings-row-browser-attach">
    <div class="settings-row-label">
      <h3>Attach to a running browser</h3>
      <p>
        Off by default. When on, a run reuses a browser the owner already started on the dedicated profile (a
        <code>DevToolsActivePort</code> file must exist); otherwise it starts its own. This never reaches your default
        profile and can be turned off at any time.
      </p>
    </div>
    <label class="check-row">
      <input
        type="checkbox"
        aria-label="Attach to a running browser"
        checked={app.browserAttachLive}
        disabled={app.browserSettingBusy}
        onchange={(event) => void app.setBrowserAttachLive(event)}
      />
      <span>{app.browserAttachLive ? 'On' : 'Off'}</span>
    </label>
  </div>

  <form class="settings-subsection" aria-labelledby="browser-hosts-title" onsubmit={(event) => void saveHosts(event)}>
    <div class="settings-row" id="settings-row-browser-hosts">
      <div class="settings-row-label">
        <h3 id="browser-hosts-title">Allowed hosts</h3>
        <p>
          One <code>host</code> or <code>host:port</code> per line, default empty. Loopback, private, link-local and
          unique-local addresses are refused unless they appear here; public <code>http</code> and <code>https</code>
          pages need no entry. The policy is re-checked on every redirect and on a navigation started by page script.
        </p>
      </div>
      <div class="settings-row-control">
        <textarea
          aria-label="Allowed browser hosts"
          rows="4"
          spellcheck="false"
          bind:value={hostsText}
          disabled={app.browserSettingBusy}
          oninput={() => { hostsDirty = true; hostsError = ''; }}
        ></textarea>
        <Button variant="ghost" size="sm" type="submit" disabled={app.browserSettingBusy}>Save allowlist</Button>
      </div>
    </div>
    {#if hostsError}
      <p class="hint hint-error" role="alert">{hostsError}</p>
    {/if}
  </form>

  <div class="settings-row" id="settings-row-browser-profile">
    <div class="settings-row-label">
      <h3>Browser profile</h3>
      <p>
        The dedicated profile keeps cookies, local storage and logins across runs; treat it as a durable credential.
        Reset it to sign out everywhere. A reset is refused while a run is using the browser.
      </p>
    </div>
    <Button variant="ghost" size="sm" onclick={() => void resetProfile()} disabled={app.browserResetBusy || app.browserBusy}>
      <RotateCcw class="icon-sm" aria-hidden="true" /> Reset browser profile
    </Button>
  </div>
</div>

<style>
  .browser-settings {
    display: grid;
    gap: 16px;
  }

  .settings-row-control {
    display: grid;
    gap: 8px;
    min-width: 260px;
  }

  textarea {
    width: 100%;
    resize: vertical;
    font-family: var(--mono, monospace);
    font-size: var(--fs-base);
  }

  .hint-error {
    color: var(--danger, #f87171);
  }
</style>
