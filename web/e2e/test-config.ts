export const mockProviderUrl = process.env.EGGUI_MOCK_PROVIDER_URL
  ?? `http://127.0.0.1:${process.env.EGGUI_MOCK_PROVIDER_PORT ?? '4174'}/v1`;
export const mockProviderOrigin = new URL(mockProviderUrl).origin;

type ChatMessageLike = { role: string; content?: unknown };

/**
 * Tools M007: a round advertises only a run's core tools, so a fixture that
 * needs a discoverable tool asks for it through `tool_search` first. A provider
 * request that used one therefore carries a discovery result beside the results
 * the fixture produced; counting the fixture's own calls means ignoring it.
 */
export function toolResults<T extends ChatMessageLike>(messages: T[]): T[] {
  return messages.filter(message => message.role === 'tool' && !isDiscoveryResult(message));
}

function isDiscoveryResult(message: ChatMessageLike): boolean {
  if (message.role !== 'tool') return false;
  try {
    const parsed = JSON.parse(String(message.content ?? '')) as { loaded?: unknown; tools?: unknown };
    return Array.isArray(parsed?.loaded) && Array.isArray(parsed?.tools);
  } catch {
    return false;
  }
}
