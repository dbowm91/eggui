export type ToastKind = 'success' | 'error' | 'warning' | 'info';

export type Toast = {
  id: number;
  kind: ToastKind;
  message: string;
  persistent: boolean;
};

let nextId = 1;
const defaultDuration: Record<ToastKind, number> = {
  success: 4200,
  info: 5200,
  warning: 7000,
  error: 0
};

class ToastController {
  items = $state<Toast[]>([]);
  private timers = new Map<number, ReturnType<typeof setTimeout>>();

  push(kind: ToastKind, message: string, options: { persistent?: boolean; duration?: number } = {}) {
    const clean = message.trim();
    if (!clean) return;
    const duplicate = this.items.find(item => item.kind === kind && item.message === clean);
    if (duplicate) return;
    const persistent = options.persistent ?? kind === 'error';
    const toast: Toast = { id: nextId++, kind, message: clean, persistent };
    this.items = [...this.items, toast].slice(-4);
    this.pruneTimers();
    if (!persistent) {
      const duration = options.duration ?? defaultDuration[kind];
      if (duration > 0) {
        this.timers.set(toast.id, setTimeout(() => this.dismiss(toast.id), duration));
      }
    }
    return toast.id;
  }

  success(message: string, options?: { persistent?: boolean; duration?: number }) {
    return this.push('success', message, options);
  }

  error(message: string, options?: { persistent?: boolean; duration?: number }) {
    return this.push('error', message, options);
  }

  warning(message: string, options?: { persistent?: boolean; duration?: number }) {
    return this.push('warning', message, options);
  }

  info(message: string, options?: { persistent?: boolean; duration?: number }) {
    return this.push('info', message, options);
  }

  dismiss(id: number) {
    const timer = this.timers.get(id);
    if (timer) clearTimeout(timer);
    this.timers.delete(id);
    this.items = this.items.filter(item => item.id !== id);
  }

  clear() {
    for (const timer of this.timers.values()) clearTimeout(timer);
    this.timers.clear();
    this.items = [];
  }

  private pruneTimers() {
    const live = new Set(this.items.map(item => item.id));
    for (const [id, timer] of this.timers) {
      if (!live.has(id)) {
        clearTimeout(timer);
        this.timers.delete(id);
      }
    }
  }
}

export const toasts = new ToastController();
