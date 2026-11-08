import { describe, expect, it } from 'vitest';
import { parseHash, routePath } from './routes';

describe('hash router', () => {
  it('normalizes the root and unknown routes to empty chat', () => {
    expect(parseHash('')).toEqual({ name: 'chat', conversationId: null });
    expect(parseHash('#/')).toEqual({ name: 'chat', conversationId: null });
    expect(parseHash('#/unknown')).toEqual({ name: 'chat', conversationId: null });
  });

  it('parses chat, connections, and settings routes', () => {
    expect(parseHash('#/chat/abc-123')).toEqual({ name: 'chat', conversationId: 'abc-123' });
    expect(parseHash('#/connections')).toEqual({ name: 'connections' });
    expect(parseHash('#/settings')).toEqual({ name: 'settings' });
  });

  it('parses the incognito route without a session identifier', () => {
    expect(parseHash('#/incognito')).toEqual({ name: 'incognito' });
    expect(parseHash('#/incognito/secret-session-id')).toEqual({ name: 'incognito' });
    expect(routePath({ name: 'incognito' })).toBe('/incognito');
    expect(routePath({ name: 'incognito' })).not.toContain('secret');
  });

  it('round-trips conversation ids through the path helper', () => {
    const route = { name: 'chat' as const, conversationId: 'a b/c' };
    expect(parseHash(`#${routePath(route)}`)).toEqual(route);
    expect(routePath({ name: 'chat', conversationId: null })).toBe('/chat');
  });
});
