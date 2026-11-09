<script lang="ts">
  import { untrack } from 'svelte';
  import { bindingPath, resolveWidgetValue, type JsonValue } from '../../widgets/a2ui';
  import type { WidgetNodeProps } from './types';

  type Check = { kind: string; value?: string | number; message?: string };

  let { node, surfaceId, model, onInput }: WidgetNodeProps = $props();

  const label = $derived(typeof node.props.label === 'string' ? node.props.label : '');
  const placeholder = $derived(typeof node.props.placeholder === 'string' ? node.props.placeholder : '');
  const variant = $derived(node.props.variant === 'textarea' ? 'textarea' : 'input');
  const checks = $derived(Array.isArray(node.props.checks) ? node.props.checks as Check[] : []);
  const path = $derived(bindingPath(node.props.value));
  let value = $state(untrack(() => {
    const next = resolveWidgetValue(node.props.value, model);
    return typeof next === 'string' ? next : '';
  }));
  // Validation is deferred until the owner has interacted: a fresh required
  // field is not invalid before they have had a chance to fill it. Once the
  // field has been blurred, later edits keep updating the visible error.
  let touched = $state(false);

  $effect(() => {
    const next = resolveWidgetValue(node.props.value, model);
    if (typeof next === 'string' && next !== value) value = next;
    if (typeof next !== 'string' && value !== '') value = '';
  });

  function checkError(candidate: string): string | null {
    for (const check of checks) {
      const kind = String(check.kind ?? '');
      const expected = typeof check.value === 'number' ? check.value : Number(check.value);
      if (kind === 'required' && !candidate.trim()) return check.message ?? 'This field is required.';
      if (kind === 'email' && candidate.trim() && !/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(candidate.trim())) {
        return check.message ?? 'Enter an email address.';
      }
      if (kind === 'minLength' && Number.isFinite(expected) && candidate.length < expected) {
        return check.message ?? `Use at least ${expected} characters.`;
      }
      if (kind === 'maxLength' && Number.isFinite(expected) && candidate.length > expected) {
        return check.message ?? `Use no more than ${expected} characters.`;
      }
    }
    return null;
  }

  const error = $derived(checkError(value));
  const shownError = $derived(touched ? error : null);
  const id = $derived(`widget-field-${surfaceId.replace(/[^A-Za-z0-9_-]/g, '-')}-${node.id.replace(/[^A-Za-z0-9_-]/g, '-')}`);

  function update(next: string) {
    value = next;
    if (path) onInput(path, next as JsonValue);
  }

  function blur() {
    touched = true;
  }
</script>

<div class="widget-field">
  <label class="widget-label" for={id}>{label}</label>
  {#if variant === 'textarea'}
    <textarea
      id={id}
      class="textarea widget-input"
      rows="3"
      maxlength="8192"
      {placeholder}
      value={value}
      aria-invalid={shownError ? 'true' : undefined}
      aria-describedby={shownError ? `${id}-error` : undefined}
      oninput={(event) => update((event.currentTarget as HTMLTextAreaElement).value)}
      onblur={blur}
    ></textarea>
  {:else}
    <input
      id={id}
      class="input widget-input"
      type="text"
      maxlength="8192"
      {placeholder}
      value={value}
      aria-invalid={shownError ? 'true' : undefined}
      aria-describedby={shownError ? `${id}-error` : undefined}
      oninput={(event) => update((event.currentTarget as HTMLInputElement).value)}
      onblur={blur}
    />
  {/if}
  {#if shownError}
    <p class="widget-field-error" id="{id}-error">{shownError}</p>
  {/if}
</div>
