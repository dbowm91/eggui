export const mockProviderUrl = process.env.EGGUI_MOCK_PROVIDER_URL
  ?? `http://127.0.0.1:${process.env.EGGUI_MOCK_PROVIDER_PORT ?? '4174'}/v1`;
export const mockProviderOrigin = new URL(mockProviderUrl).origin;
