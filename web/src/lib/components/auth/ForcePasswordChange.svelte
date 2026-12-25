<script lang="ts">
  import type { AuthFailure } from '../../auth-client';

  type Props = {
    busy?: boolean;
    error?: AuthFailure | null;
    onSubmit?: (currentPassword: string, newPassword: string) => void;
  };

  let { busy = false, error = null, onSubmit }: Props = $props();
  let currentPassword = $state('');
  let newPassword = $state('');
  let confirmation = $state('');
  let confirmationMatches = $derived(newPassword === confirmation);
  let confirmationMismatch = $derived(confirmation.length > 0 && !confirmationMatches);

  function handleSubmit(event: SubmitEvent): void {
    event.preventDefault();
    if (!busy && confirmationMatches) onSubmit?.(currentPassword, newPassword);
  }
</script>

<main class="auth-page">
  <section class="auth-card" aria-labelledby="password-change-title">
    <header class="auth-heading">
      <h1 id="password-change-title">Change your password</h1>
      <p>Choose a new password to finish setting up your account.</p>
    </header>

    <form class="auth-form" onsubmit={handleSubmit}>
      <label class="field">
        <span>Current password</span>
        <input
          class="input"
          type="password"
          name="current-password"
          autocomplete="current-password"
          bind:value={currentPassword}
          required
        />
      </label>

      <label class="field">
        <span>New password</span>
        <input
          class="input"
          type="password"
          name="new-password"
          autocomplete="new-password"
          aria-describedby="password-rule"
          minlength="12"
          bind:value={newPassword}
          required
        />
        <span class="hint" id="password-rule">Your new password must be at least 12 characters.</span>
      </label>

      <label class="field">
        <span>Confirm new password</span>
        <input
          class="input"
          type="password"
          name="confirm-password"
          autocomplete="new-password"
          aria-invalid={confirmationMismatch ? 'true' : undefined}
          aria-describedby={confirmationMismatch ? 'password-confirm-error' : undefined}
          bind:value={confirmation}
          required
        />
        {#if confirmationMismatch}
          <span class="hint hint-error" id="password-confirm-error" role="alert">Passwords do not match.</span>
        {/if}
      </label>

      {#if error}
        <div class="alert alert--error auth-error" role="alert">
          <span>{error.message}</span>
          {#if error.code === 'rate_limited' && error.retryAfterMs !== null}
            <span>Try again in {Math.ceil(error.retryAfterMs / 1000)} seconds.</span>
          {/if}
        </div>
      {/if}

      <button class="btn btn--primary auth-submit" type="submit" disabled={busy || !confirmationMatches}>
        {busy ? 'Changing password…' : 'Change password'}
      </button>
    </form>
  </section>
</main>

<style>
  .auth-page {
    display: grid;
    place-items: center;
    min-height: 100vh;
    padding: var(--space-4);
    background: var(--bg);
    color: var(--text);
  }

  .auth-card {
    display: grid;
    gap: var(--space-5);
    width: min(100%, 420px);
    padding: var(--space-6);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface);
    box-shadow: var(--shadow-card);
  }

  .auth-heading {
    display: grid;
    gap: var(--space-2);
  }

  .auth-heading h1,
  .auth-heading p {
    margin: 0;
  }

  .auth-heading h1 {
    font-size: var(--fs-3xl);
  }

  .auth-heading p {
    color: var(--muted);
  }

  .auth-form {
    display: grid;
    gap: var(--space-4);
  }

  .auth-error {
    display: grid;
    gap: var(--space-1);
    margin: 0;
  }

  .auth-submit {
    width: 100%;
  }
</style>
