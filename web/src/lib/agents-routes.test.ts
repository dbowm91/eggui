import { describe, expect, it } from 'vitest';
import { parseHash, routePath } from './routes';

describe('agents hash routes', () => {
  it('supports the tree and arbitrary encoded agent ids', () => {
    expect(parseHash('#/agents')).toEqual({ name: 'agents', agentId: null });
    expect(parseHash('#/agents/lead-1')).toEqual({ name: 'agents', agentId: 'lead-1' });
    expect(parseHash('#/agents/a%20b%2Fc')).toEqual({ name: 'agents', agentId: 'a b/c' });
    expect(routePath({ name: 'agents', agentId: null })).toBe('/agents');
    expect(routePath({ name: 'agents', agentId: 'a b/c' })).toBe('/agents/a%20b%2Fc');
  });

  it('round-trips group boards and the owner queue while unknown routes fall back to chat', () => {
    expect(parseHash('#/groups')).toEqual({ name: 'groups', groupId: null });
    expect(parseHash('#/groups/group%20one')).toEqual({ name: 'groups', groupId: 'group one' });
    expect(routePath({ name: 'groups', groupId: 'group one' })).toBe('/groups/group%20one');
    expect(parseHash('#/queue')).toEqual({ name: 'queue' });
    expect(routePath({ name: 'queue' })).toBe('/queue');
    expect(parseHash('#/unknown')).toEqual({ name: 'chat', conversationId: null });
  });
});
