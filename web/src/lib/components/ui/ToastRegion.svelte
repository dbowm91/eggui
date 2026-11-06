<script lang="ts">
  import { AlertCircle, CheckCircle2, Info, TriangleAlert, X } from '@lucide/svelte';
  import { toasts } from '../../toasts.svelte';

  const icons = {
    success: CheckCircle2,
    error: AlertCircle,
    warning: TriangleAlert,
    info: Info
  } as const;
</script>

<div class="toast-region" aria-live="polite" aria-relevant="additions">
  {#each toasts.items as toast (toast.id)}
    {@const ToastIcon = icons[toast.kind]}
    <div class="toast toast--{toast.kind}" role={toast.kind === 'error' ? 'alert' : 'status'}>
      <ToastIcon class="icon" aria-hidden="true" />
      <p class="toast-message">{toast.message}</p>
      <button
        class="toast-close"
        type="button"
        aria-label="Dismiss notification"
        onclick={() => toasts.dismiss(toast.id)}
      >
        <X class="icon-sm" aria-hidden="true" />
      </button>
    </div>
  {/each}
</div>
