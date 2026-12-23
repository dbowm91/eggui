export type CapabilitySearchFields = {
  model: string;
  connection: string;
  detected: string;
  source: string;
  override: string;
};

export const CAPABILITY_COLLAPSED_LIMIT = 6;

export function filterCapabilityRows<T extends CapabilitySearchFields>(rows: readonly T[], query: string): T[] {
  const needle = query.trim().toLowerCase();
  if (!needle) return [...rows];

  return rows.filter(row =>
    [row.model, row.connection, row.detected, row.source, row.override]
      .some(value => value.toLowerCase().includes(needle))
  );
}

export function visibleCapabilityRows<T extends CapabilitySearchFields>(
  rows: readonly T[],
  query: string,
  expanded: boolean
): T[] {
  return query.trim() || expanded ? [...rows] : rows.slice(0, CAPABILITY_COLLAPSED_LIMIT);
}

export function shouldShowSectionIndex(sectionCount: number): boolean {
  return sectionCount > 1;
}

export function webSearchStatusLabel(preferenceEnabled: boolean, serviceEnabled: boolean): string {
  if (!preferenceEnabled) return 'Off';
  return serviceEnabled ? 'On' : 'On · service unavailable';
}
