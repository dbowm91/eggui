import { sha256Hex } from '../sha256';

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

export function isValidWidgetId(value: string): boolean {
  return /^chart-[0-9a-f]{16}$/.test(value);
}

export function isValidSpecHash(value: string): boolean {
  return /^[0-9a-f]{64}$/.test(value);
}
