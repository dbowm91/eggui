import { sha256Hex } from '../sha256';

export const SNAPSHOT_WRITE_RETRY_DELAYS_MS = [500, 1_500, 4_000] as const;

export type SnapshotWriteStatusClass = 'network' | 'http_4xx' | 'http_5xx' | 'unknown';

export type SnapshotWriteRetryOptions = {
  delays?: readonly number[];
  sleep?: (delayMs: number) => Promise<void>;
};

function responseStatus(error: unknown): number | null {
  if (error === null || typeof error !== 'object') return null;
  const status = (error as { status?: unknown }).status;
  return typeof status === 'number' && Number.isFinite(status) ? status : null;
}

/** Status class for one bounded debug line; never includes a payload. */
export function snapshotWriteStatusClass(error: unknown): SnapshotWriteStatusClass {
  const status = responseStatus(error);
  if (status !== null) {
    if (status >= 400 && status < 500) return 'http_4xx';
    if (status >= 500 && status < 600) return 'http_5xx';
    return 'unknown';
  }
  return error instanceof TypeError ? 'network' : 'unknown';
}

function shouldRetrySnapshotWrite(error: unknown): boolean {
  const statusClass = snapshotWriteStatusClass(error);
  return statusClass === 'network' || statusClass === 'http_5xx';
}

function defaultSleep(delayMs: number): Promise<void> {
  return new Promise(resolve => setTimeout(resolve, delayMs));
}

/**
 * Retries only transient failures. A 400/404 is a permanent client or
 * ownership error, so those settle after one attempt; the caller decides
 * whether the local chart can still render (it can).
 */
export async function retrySnapshotWrite(
  write: () => Promise<void>,
  options: SnapshotWriteRetryOptions = {}
): Promise<{ ok: true } | { ok: false; error: unknown }> {
  const delays = options.delays ?? SNAPSHOT_WRITE_RETRY_DELAYS_MS;
  const sleep = options.sleep ?? defaultSleep;
  for (let attempt = 0; ; attempt += 1) {
    try {
      await write();
      return { ok: true };
    } catch (error) {
      if (attempt >= delays.length || !shouldRetrySnapshotWrite(error)) {
        return { ok: false, error };
      }
      await sleep(delays[attempt]);
    }
  }
}

export type ChartWidgetIdentity = {
  widget_id: string;
  spec_sha256: string;
};

/**
 * Must match the Rust server exactly: chart fence index (chart fences only),
 * LF-normalized fence body with no trailing newline.
 */
export function chartWidgetIdentity(fenceIndex: number, rawSpec: string): ChartWidgetIdentity {
  const specSha = sha256Hex(rawSpec);
  const identity = sha256Hex(`${fenceIndex}:${rawSpec}`);
  return {
    widget_id: `chart-${identity.slice(0, 16)}`,
    spec_sha256: specSha
  };
}

/**
 * Identity for a `Chart` component inside a `ui` fence. The `ui:` prefix
 * domain-separates the hash input from a chart fence at the same index, and
 * the surface and component ids keep two charts in one surface distinct.
 * `rawSpec` is the client-side chart spec JSON from `chartSpecFromProps`, so
 * the hash is stable across reloads.
 */
export function chartComponentIdentity(
  fenceIndex: number,
  surfaceId: string,
  componentId: string,
  rawSpec: string
): ChartWidgetIdentity {
  const specSha = sha256Hex(rawSpec);
  const identity = sha256Hex(`ui:${fenceIndex}:${surfaceId}:${componentId}`);
  return {
    widget_id: `chart-${identity.slice(0, 16)}`,
    spec_sha256: specSha
  };
}

export function isValidWidgetId(value: string): boolean {
  return /^chart-[0-9a-f]{16}$/.test(value);
}

export function isValidSpecHash(value: string): boolean {
  return /^[0-9a-f]{64}$/.test(value);
}
