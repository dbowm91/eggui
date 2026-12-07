import type { CapabilityPolicyEntry } from './client-api.generated';

export type PolicyMode = 'allow' | 'ask' | 'block';

/** The parent's already-loaded capability list. This module never fetches it. */
export interface ExistingCapability {
  capability: string;
  capability_class: string;
  granted: boolean;
}

export type { CapabilityPolicyEntry };

export const POLICY_MODES: readonly PolicyMode[] = ['allow', 'ask', 'block'];

export const ALLOW_UNAVAILABLE_REASON =
  'The server has not confirmed this capability as a low-risk read-only action, so allow cannot skip its one-time approval.';

/**
 * Merge the parent's capability list with the server's policy rows. A
 * capability the parent knows and the server does not keeps its default
 * (ask when granted, block when not); a capability only the server knows is
 * still listed, so a blocked policy row is visible.
 */
export function mergePolicyEntries(
  existing: readonly ExistingCapability[],
  serverEntries: readonly Partial<CapabilityPolicyEntry>[]
): CapabilityPolicyEntry[] {
  const named = serverEntries.filter(
    (entry): entry is CapabilityPolicyEntry & { capability: string } => typeof entry.capability === 'string'
  );
  const byCapability = new Map(named.map(entry => [entry.capability, entry]));
  const names = new Set<string>([
    ...existing.map(capability => capability.capability),
    ...named.map(entry => entry.capability)
  ]);
  return [...names].map(name => {
    const base = existing.find(capability => capability.capability === name);
    const policy = byCapability.get(name);
    const granted = policy?.granted ?? base?.granted ?? false;
    return {
      capability: name,
      capability_class: policy?.capability_class ?? base?.capability_class ?? 'third_leg',
      granted,
      mode: policy?.mode ?? (granted ? 'ask' : 'block'),
      allow_available: policy?.allow_available ?? false,
      allow_disabled_reason: policy?.allow_disabled_reason ?? ALLOW_UNAVAILABLE_REASON,
      updated_at_ms: policy?.updated_at_ms ?? null
    } as CapabilityPolicyEntry;
  });
}

/** The optimistic update the panel shows while the change is in flight. */
export function optimisticPolicyMode(
  entries: readonly CapabilityPolicyEntry[],
  capability: string,
  mode: PolicyMode
): CapabilityPolicyEntry[] {
  return entries.map(entry => (entry.capability === capability ? { ...entry, mode } : entry));
}

/** The plain sentence that says what the mode still requires. */
export function explanationFor(mode: PolicyMode): string {
  switch (mode) {
    case 'allow':
      return 'Only executor-confirmed low-risk reads may skip approval. Writes, installs, registrations and sends still need one-time approval.';
    case 'ask':
      return 'Calls require the existing single-use approval before they execute.';
    case 'block':
      return 'Calls are refused, and pending approvals for this capability are expired.';
  }
}
