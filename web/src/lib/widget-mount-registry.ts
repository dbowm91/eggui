/**
 * Client-side mounted-widget budget for MCP Apps iframes.
 *
 * A long conversation can hold dozens of stored `widget` parts. Only the ones
 * near the viewport are mounted (see `LazyMount`); this registry enforces the
 * hard cap of 24 *mounted iframes* and evicts the least recently visible
 * off-screen widget when a new one would exceed it.
 *
 * The policy is deliberately smaller than the server's 64-session budget and is
 * independent of it: one tab never mounts more than the cap, while a second tab
 * still consumes the shared server budget.
 *
 * Kept as a plain module with an injectable clock so the ordering rules are
 * unit-testable without a browser.
 */

export const MAX_MOUNTED_WIDGETS = 24;

export interface MountedWidget {
  /** Last time this widget was known to intersect the viewport. */
  lastVisibleAt: number;
  /** True while the widget intersects the viewport; such a widget is never evicted. */
  intersecting: boolean;
  /** Asks the owning `LazyMount` to unmount its iframe and show the unloaded card. */
  evict: () => void;
}

export class WidgetMountRegistry {
  private readonly widgets = new Map<string, MountedWidget>();
  private readonly evicted = new Set<string>();

  constructor(
    private readonly cap: number = MAX_MOUNTED_WIDGETS,
    private readonly now: () => number = Date.now
  ) {}

  get size(): number {
    return this.widgets.size;
  }

  has(id: string): boolean {
    return this.widgets.has(id);
  }

  isEvicted(id: string): boolean {
    return this.evicted.has(id);
  }

  /** Test seam: the ids evicted since the last `clear()`. */
  evictedIds(): string[] {
    return [...this.evicted];
  }

  /**
   * Register a newly mounted widget and enforce the cap. The new widget is
   * protected from its own enforcement pass. When every other widget is
   * intersecting, the cap is exceeded rather than evicting what the owner can
   * see; the plan's stop condition prefers that to evicting a visible widget.
   */
  acquire(id: string, evict: () => void): boolean {
    if (!this.widgets.has(id)) {
      this.widgets.set(id, {
        lastVisibleAt: this.now(),
        intersecting: true,
        evict
      });
    }
    this.evicted.delete(id);
    this.enforce(id);
    return this.widgets.has(id);
  }

  /** The widget is visible again (or for the first time): refresh its LRU time. */
  touch(id: string): void {
    const widget = this.widgets.get(id);
    if (!widget) return;
    widget.lastVisibleAt = this.now();
    widget.intersecting = true;
  }

  /**
   * Track whether the widget is on screen. An off-screen widget can be evicted;
   * an intersecting one cannot. Becoming visible also refreshes its LRU time.
   */
  setIntersecting(id: string, intersecting: boolean): void {
    const widget = this.widgets.get(id);
    if (!widget) return;
    widget.intersecting = intersecting;
    if (intersecting) widget.lastVisibleAt = this.now();
  }

  /** The widget was unmounted deliberately (navigation, reload, conversation switch). */
  release(id: string): void {
    this.widgets.delete(id);
    this.evicted.delete(id);
  }

  clear(): void {
    this.widgets.clear();
    this.evicted.clear();
  }

  private enforce(protectedId: string): void {
    while (this.widgets.size > this.cap) {
      let victim: [string, MountedWidget] | null = null;
      for (const entry of this.widgets) {
        if (entry[0] === protectedId || entry[1].intersecting) continue;
        if (!victim || entry[1].lastVisibleAt < victim[1].lastVisibleAt) victim = entry;
      }
      if (!victim) return;
      const [id, widget] = victim;
      this.widgets.delete(id);
      this.evicted.add(id);
      widget.evict();
    }
  }
}

/** One registry per browser tab. */
export const widgetMountRegistry = new WidgetMountRegistry();
