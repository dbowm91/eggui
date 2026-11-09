/** Bounded, clock-injectable link-open tracker for one widget. */

export const LINK_OPEN_LIMIT = 5;
export const LINK_OPEN_WINDOW_MS = 60_000;

export type LinkThrottleOptions = {
  limit?: number;
  windowMs?: number;
  /** Injectable clock in milliseconds; defaults to `Date.now`. */
  now?: () => number;
};

type WidgetOpens = {
  opens: number[];
  origins: Map<string, number[]>;
};

/**
 * Records link opens per widget key and per origin. At most `limit` opens are
 * allowed in a rolling `windowMs` window per widget; the origin map exists so
 * one widget's opens to different origins stay attributable and isolated.
 */
export class LinkThrottle {
  readonly limit: number;
  readonly windowMs: number;
  private readonly now: () => number;
  private readonly widgets = new Map<string, WidgetOpens>();

  constructor(options: LinkThrottleOptions = {}) {
    this.limit = options.limit ?? LINK_OPEN_LIMIT;
    this.windowMs = options.windowMs ?? LINK_OPEN_WINDOW_MS;
    this.now = options.now ?? Date.now;
  }

  /** Consume one open when the widget is under its limit. */
  allow(widgetKey: string, origin: string): boolean {
    const now = this.now();
    let entry = this.widgets.get(widgetKey);
    if (!entry) {
      entry = { opens: [], origins: new Map() };
      this.widgets.set(widgetKey, entry);
    }
    prune(entry.opens, now, this.windowMs);
    if (entry.opens.length >= this.limit) return false;
    entry.opens.push(now);
    const originOpens = entry.origins.get(origin) ?? [];
    prune(originOpens, now, this.windowMs);
    originOpens.push(now);
    entry.origins.set(origin, originOpens);
    return true;
  }

  /** Opens recorded for this widget inside the current window. */
  count(widgetKey: string): number {
    const entry = this.widgets.get(widgetKey);
    if (!entry) return 0;
    prune(entry.opens, this.now(), this.windowMs);
    return entry.opens.length;
  }

  /** Opens recorded for this widget and origin inside the current window. */
  originCount(widgetKey: string, origin: string): number {
    const entry = this.widgets.get(widgetKey);
    if (!entry) return 0;
    const originOpens = entry.origins.get(origin);
    if (!originOpens) return 0;
    prune(originOpens, this.now(), this.windowMs);
    return originOpens.length;
  }

  reset(): void {
    this.widgets.clear();
  }
}

function prune(timestamps: number[], now: number, windowMs: number): void {
  const cutoff = now - windowMs;
  let keepFrom = 0;
  while (keepFrom < timestamps.length && timestamps[keepFrom] <= cutoff) keepFrom += 1;
  if (keepFrom > 0) timestamps.splice(0, keepFrom);
}

/** Host-wide tracker used by the widget bridge. */
export const widgetLinkThrottle = new LinkThrottle();

/** Clear every widget's window; called on a conversation switch and in tests. */
export function clearWidgetLinkThrottle(): void {
  widgetLinkThrottle.reset();
}
