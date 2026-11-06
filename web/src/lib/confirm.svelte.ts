export type ConfirmOptions = {
  title: string;
  message: string;
  confirmLabel?: string;
  cancelLabel?: string;
  danger?: boolean;
};

class ConfirmController {
  open = $state(false);
  title = $state('');
  message = $state('');
  confirmLabel = $state('Confirm');
  cancelLabel = $state('Cancel');
  danger = $state(false);
  private resolver: ((value: boolean) => void) | null = null;
  private focusReturn: HTMLElement | null = null;

  ask(options: ConfirmOptions): Promise<boolean> {
    if (this.resolver) this.resolver(false);
    this.focusReturn = typeof document !== 'undefined' && document.activeElement instanceof HTMLElement ? document.activeElement : null;
    this.title = options.title;
    this.message = options.message;
    this.confirmLabel = options.confirmLabel ?? 'Confirm';
    this.cancelLabel = options.cancelLabel ?? 'Cancel';
    this.danger = options.danger ?? false;
    this.open = true;
    return new Promise(resolve => {
      this.resolver = resolve;
    });
  }

  accept() {
    const resolver = this.resolver;
    this.resolver = null;
    this.open = false;
    this.restoreFocus();
    resolver?.(true);
  }

  cancel() {
    const resolver = this.resolver;
    this.resolver = null;
    this.open = false;
    this.restoreFocus();
    resolver?.(false);
  }

  private restoreFocus() {
    const target = this.focusReturn;
    this.focusReturn = null;
    if (target) requestAnimationFrame(() => target.focus());
  }

  onOpenChange(open: boolean) {
    if (!open && this.resolver) this.cancel();
  }
}

export const confirmDialog = new ConfirmController();
