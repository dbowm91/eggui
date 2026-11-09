/** Shared SVG geometry for the hand-written chart renderers. */

export type Point = { x: number; y: number };
export type NullablePoint = Point | null;
export type StackPoint = { lower: number; upper: number } | null;

export const CHART_FONT_SIZE = 11;
export const CHART_HEIGHT = 280;
/** Figure padding, kicker, title and action row around the 280px plot. */
export const CHART_CAPTION_CHROME = 64;
/** Height reserved by a query-backed chart's lazy placeholder. */
export const CHART_PLACEHOLDER_HEIGHT = CHART_HEIGHT + CHART_CAPTION_CHROME;

let chartCounter = 0;

/** Unique per chart instance so SVG pattern ids never collide in one document. */
export function chartUid(): string {
  chartCounter += 1;
  return `chart-${chartCounter}`;
}

export function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

export function roundNumber(value: number, digits = 10): number {
  if (!Number.isFinite(value) || Math.abs(value) >= 1e15 || (value !== 0 && Math.abs(value) < 1e-9)) {
    return value;
  }
  const factor = 10 ** digits;
  return Math.round(value * factor) / factor;
}

function niceStep(raw: number): number {
  if (!Number.isFinite(raw) || raw <= 0) return 1;
  const exponent = Math.floor(Math.log10(raw));
  const fraction = raw / 10 ** exponent;
  const niceFraction = fraction <= 1 ? 1 : fraction <= 2 ? 2 : fraction <= 2.5 ? 2.5 : fraction <= 5 ? 5 : 10;
  return niceFraction * 10 ** exponent;
}

export type NumericDomain = { min: number; max: number; ticks: number[] };

/** A padded, tick-aligned domain that is safe for all-negative and all-zero data. */
export function niceDomain(
  inputMin: number,
  inputMax: number,
  options: { beginAtZero?: boolean; count?: number } = {}
): NumericDomain {
  let min = Number.isFinite(inputMin) ? inputMin : 0;
  let max = Number.isFinite(inputMax) ? inputMax : 1;
  if (options.beginAtZero) {
    min = Math.min(min, 0);
    max = Math.max(max, 0);
  }
  if (min === max) {
    if (min === 0) return { min: 0, max: 1, ticks: [0, 1] };
    const pad = Math.max(Math.abs(min) * 0.2, 1);
    min -= pad;
    max += pad;
  }
  const span = max - min;
  if (!Number.isFinite(span) || span <= 0) {
    return { min: 0, max: 1, ticks: [0, 1] };
  }
  const step = niceStep(span / Math.max(2, options.count ?? 5));
  if (!Number.isFinite(step) || step <= 0) {
    return { min: 0, max: 1, ticks: [0, 1] };
  }
  const niceMin = Math.floor(min / step) * step;
  const niceMax = Math.ceil(max / step) * step;
  if (!Number.isFinite(niceMin) || !Number.isFinite(niceMax) || niceMax <= niceMin) {
    return { min: 0, max: 1, ticks: [0, 1] };
  }
  const ticks: number[] = [];
  const tickCount = Math.min(64, Math.floor((niceMax - niceMin) / step));
  for (let index = 0; index <= tickCount; index += 1) {
    ticks.push(roundNumber(niceMin + index * step));
  }
  if (ticks.length < 2) ticks.push(roundNumber(niceMax));
  return { min: roundNumber(niceMin), max: roundNumber(niceMax), ticks };
}

/** Pixel position inside a plot box for a value on a numeric domain. */
export function valueToPixel(value: number, domain: NumericDomain, top: number, height: number): number {
  if (!Number.isFinite(value)) return top + height;
  const span = domain.max - domain.min || 1;
  return top + ((domain.max - value) / span) * height;
}

/** Lower/upper value bounds for grouped, stacked, negative and positive marks. */
export function stackSeries(valuesList: Array<Array<number | null>>, stacked: boolean): StackPoint[][] {
  if (!stacked) {
    return valuesList.map(values =>
      values.map(value =>
        value === null ? null : { lower: Math.min(0, value), upper: Math.max(0, value) }
      )
    );
  }

  const count = valuesList[0]?.length ?? 0;
  const positives = new Array<number>(count).fill(0);
  const negatives = new Array<number>(count).fill(0);

  return valuesList.map(values =>
    values.map((value, index) => {
      if (value === null) return null;
      if (value >= 0) {
        const lower = positives[index];
        positives[index] = lower + value;
        return { lower, upper: positives[index] };
      }
      const upper = negatives[index];
      negatives[index] = upper + value;
      return { lower: negatives[index], upper };
    })
  );
}

export function linePath(points: NullablePoint[]): string {
  let path = '';
  let drawing = false;
  for (const point of points) {
    if (!point) {
      drawing = false;
      continue;
    }
    path += `${drawing ? ' L' : ' M'} ${roundNumber(point.x)} ${roundNumber(point.y)}`;
    drawing = true;
  }
  return path.trim();
}

/** Closed polygon between an upper and lower boundary, split at gaps. */
export function areaPath(upper: NullablePoint[], lower: NullablePoint[]): string {
  const length = Math.min(upper.length, lower.length);
  let path = '';
  let runStart = -1;

  const closeRun = (end: number) => {
    if (runStart < 0) return;
    const top = upper.slice(runStart, end + 1) as Point[];
    const bottom = lower.slice(runStart, end + 1) as Point[];
    if (!top.length || !bottom.length) {
      runStart = -1;
      return;
    }
    path += ` M ${roundNumber(top[0].x)} ${roundNumber(top[0].y)}`;
    for (let index = 1; index < top.length; index += 1) {
      path += ` L ${roundNumber(top[index].x)} ${roundNumber(top[index].y)}`;
    }
    for (let index = bottom.length - 1; index >= 0; index -= 1) {
      path += ` L ${roundNumber(bottom[index].x)} ${roundNumber(bottom[index].y)}`;
    }
    path += ' Z';
    runStart = -1;
  };

  for (let index = 0; index < length; index += 1) {
    const hasPoint = Boolean(upper[index] && lower[index]);
    if (hasPoint && runStart < 0) runStart = index;
    if (!hasPoint && runStart >= 0) closeRun(index - 1);
  }
  if (runStart >= 0) closeRun(length - 1);
  return path.trim();
}

function polarPoint(cx: number, cy: number, radius: number, angle: number): Point {
  return { x: cx + radius * Math.cos(angle), y: cy + radius * Math.sin(angle) };
}

/** Pie/donut slice with an optional inner radius; supports a full circle. */
export function arcPath(
  cx: number,
  cy: number,
  outer: number,
  inner: number,
  startAngle: number,
  endAngle: number
): string {
  const fullCircle = endAngle - startAngle >= Math.PI * 2 - 0.000001;

  if (fullCircle) {
    const top = `${roundNumber(cx)} ${roundNumber(cy - outer)}`;
    const bottom = `${roundNumber(cx)} ${roundNumber(cy + outer)}`;
    let path = `M ${top} A ${outer} ${outer} 0 1 1 ${bottom} A ${outer} ${outer} 0 1 1 ${top}`;
    if (inner > 0) {
      const innerTop = `${roundNumber(cx)} ${roundNumber(cy - inner)}`;
      const innerBottom = `${roundNumber(cx)} ${roundNumber(cy + inner)}`;
      path += ` M ${innerTop} A ${inner} ${inner} 0 1 0 ${innerBottom} A ${inner} ${inner} 0 1 0 ${innerTop}`;
    }
    return `${path} Z`;
  }

  const startOuter = polarPoint(cx, cy, outer, startAngle);
  const endOuter = polarPoint(cx, cy, outer, endAngle);
  const largeArc = endAngle - startAngle > Math.PI ? 1 : 0;
  let path = `M ${roundNumber(startOuter.x)} ${roundNumber(startOuter.y)} A ${outer} ${outer} 0 ${largeArc} 1 ${roundNumber(endOuter.x)} ${roundNumber(endOuter.y)}`;

  if (inner > 0) {
    const startInner = polarPoint(cx, cy, inner, startAngle);
    const endInner = polarPoint(cx, cy, inner, endAngle);
    path += ` L ${roundNumber(endInner.x)} ${roundNumber(endInner.y)} A ${inner} ${inner} 0 ${largeArc} 0 ${roundNumber(startInner.x)} ${roundNumber(startInner.y)}`;
  } else {
    path += ` L ${roundNumber(cx)} ${roundNumber(cy)}`;
  }
  return `${path} Z`;
}

export function estimateTextWidth(text: string, fontSize = CHART_FONT_SIZE): number {
  return clamp(text.length * fontSize * 0.58 + 16, 48, 260);
}

/** Shows at most `max` x labels by keeping every `stride`-th category. */
export function categoryStride(count: number, max: number): number {
  if (count <= 0 || max <= 0) return 1;
  return Math.max(1, Math.ceil(count / max));
}
