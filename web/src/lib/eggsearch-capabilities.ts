// The Eggsearch capability rules the web UI shares with the server
// (ADR-0037). Readiness is a capability set, never a tool name: Eggsearch
// 0.4.4 and 0.4.5 advertise different names for the same reads, and a tool
// preset hides a tool without disabling it.

/**
 * Deep research needs multi-source research and a batch read. The batch read
 * is the canonical `fetch` or the legacy `batch_fetch`.
 */
export function deepResearchAvailable(tools: readonly string[]): boolean {
  const names = new Set(tools);
  return names.has('research_search') && (names.has('batch_fetch') || names.has('fetch'));
}

/**
 * The knowledge brief is advertised only by Eggsearch 0.4.5 and later, and a
 * preset can hide it. A hidden tool is not a broken server.
 */
export function knowledgeBriefAvailable(tools: readonly string[]): boolean {
  return tools.includes('knowledge_brief');
}
