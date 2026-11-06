<script lang="ts">
  import { AlertDialog } from 'bits-ui';
  import { confirmDialog } from '../../confirm.svelte';
  import { withoutStyle } from './props';
</script>

<AlertDialog.Root open={confirmDialog.open} onOpenChange={(open) => confirmDialog.onOpenChange(open)}>
  <AlertDialog.Overlay>
    {#snippet child({ props })}
      {@const overlayProps = withoutStyle(props)}
      <div {...overlayProps} class="dialog-overlay"></div>
    {/snippet}
  </AlertDialog.Overlay>
  <AlertDialog.Content preventScroll={false}>
    {#snippet child({ props })}
      {@const contentProps = withoutStyle(props)}
      <div {...contentProps} class="dialog-content">
        <div class="dialog-header">
          <AlertDialog.Title class="dialog-title">{confirmDialog.title}</AlertDialog.Title>
        </div>
        <div class="dialog-body">
          <AlertDialog.Description class="dialog-description">{confirmDialog.message}</AlertDialog.Description>
        </div>
        <div class="dialog-footer">
          <AlertDialog.Cancel class="btn btn--secondary" onclick={() => confirmDialog.cancel()}>
            {confirmDialog.cancelLabel}
          </AlertDialog.Cancel>
          <AlertDialog.Action
            class="btn {confirmDialog.danger ? 'btn--danger' : 'btn--primary'}"
            onclick={() => confirmDialog.accept()}
          >
            {confirmDialog.confirmLabel}
          </AlertDialog.Action>
        </div>
      </div>
    {/snippet}
  </AlertDialog.Content>
</AlertDialog.Root>
