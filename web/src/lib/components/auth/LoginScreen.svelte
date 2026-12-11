<script lang="ts">
  import { onMount } from 'svelte';
  import type { AuthFailure } from '../../auth-client';

  type Props = {
    busy?: boolean;
    error?: AuthFailure | null;
    onSubmit?: (username: string, password: string) => void;
  };

  let { busy = false, error = null, onSubmit }: Props = $props();
  let username = $state('');
  let password = $state('');
  let usernameInput: HTMLInputElement | undefined;

  onMount(() => usernameInput?.focus());

  function handleSubmit(event: SubmitEvent): void {
    event.preventDefault();
    if (!busy) onSubmit?.(username, password);
  }
</script>

<main class="auth-page">
  <section class="auth-card" aria-labelledby="login-title">
    <header class="auth-heading">
      <h1 id="login-title">Sign in to EggUI</h1>
      <p>Use your account to continue to your workspace.</p>
    </header>

    <form class="auth-form" onsubmit={handleSubmit}>
      <label class="field">
        <span>Username</span>
        <input
          class="input"
          type="text"
          name="username"
          autocomplete="username"
          bind:value={username}
          bind:this={usernameInput}
          required
        />
      </label>

      <label class="field">
        <span>Password</span>
        <input
          class="input"
          type="password"
          name="password"
          autocomplete="current-password"
          bind:value={password}
          required
        />
      </label>

      {#if error}
        <div class="alert alert--error auth-error" role="alert">
          <span>{error.message}</span>
          {#if error.code === 'rate_limited' && error.retryAfterMs !== null}
            <span>Try again in {Math.ceil(error.retryAfterMs / 1000)} seconds.</span>
          {/if}
        </div>
      {/if}

      <button class="btn btn--primary auth-submit" type="submit" disabled={busy}>
        {busy ? 'Signing in…' : 'Sign in'}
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
