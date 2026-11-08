export type ConfirmOptions = {
  title: string;
  message: string;
  confirmLabel?: string;
  cancelLabel?: string;
  danger?: boolean;
  optionLabel?: string;
  optionHelp?: string;
};

export type ConfirmResult = {
  confirmed: boolean;
  option: boolean;
};

class ConfirmController {
  open = $state(false);
  title = $state('');
  message = $state('');
  confirmLabel = $state('Confirm');
  cancelLabel = $state('Cancel');
  danger = $state(false);
  optionLabel = $state('');
  optionHelp = $state('');
  optionChecked = $state(false);
  private resolver: ((value: ConfirmResult) => void) | null = null;
  private focusReturn: HTMLElement | null = null;

  ask(options: ConfirmOptions): Promise<boolean> {
    return this.askWithOption(options).then(result => result.confirmed);
  }

  askWithOption(options: ConfirmOptions): Promise<ConfirmResult> {
    if (this.resolver) this.resolver({ confirmed: false, option: false });
    this.focusReturn = typeof document !== 'undefined' && document.activeElement instanceof HTMLElement ? document.activeElement : null;
    this.title = options.title;
    this.message = options.message;
    this.confirmLabel = options.confirmLabel ?? 'Confirm';
    this.cancelLabel = options.cancelLabel ?? 'Cancel';
    this.danger = options.danger ?? false;
    this.optionLabel = options.optionLabel ?? '';
    this.optionHelp = options.optionHelp ?? '';
    this.optionChecked = false;
    this.open = true;
    return new Promise(resolve => {
      this.resolver = resolve;
    });
  }

  accept() {
    const resolver = this.resolver;
    const option = this.optionLabel ? this.optionChecked : false;
    this.resolver = null;
    this.open = false;
    this.restoreFocus();
    resolver?.({ confirmed: true, option });
  }

  cancel() {
    const resolver = this.resolver;
    this.resolver = null;
    this.open = false;
    this.restoreFocus();
    resolver?.({ confirmed: false, option: false });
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
