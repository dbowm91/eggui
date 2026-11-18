import { beforeEach, describe, expect, it } from 'vitest';
import { app } from './app-state.svelte';
import type { Connection, Model } from './api';

const connection: Connection = {
  id: 'conn-1',
  name: 'Mock provider',
  base_url: 'http://127.0.0.1:1/v1',
  models_url: null,
  authentication_configured: false,
  send_opencode_session: false
};

const models: Model[] = [
  {
    id: 'thinker',
    owned_by: null,
    thinking: { levels: ['low', 'high'], default: null, source: 'provider' }
  },
  { id: 'plain', owned_by: null }
];

describe('thinking level selection', () => {
  beforeEach(() => {
    app.connections = [connection];
    app.modelsByConnection = { 'conn-1': models };
    app.selectedConnectionId = 'conn-1';
    app.selectedModelId = 'thinker';
    app.thinkingByModel = {};
  });

  it('exposes only the levels the model advertises', () => {
    expect(app.selectedThinkingLevels).toEqual(['low', 'high']);
    expect(app.selectedThinkingLevel).toBe('');

    app.selectedModelId = 'plain';
    expect(app.selectedThinkingLevels).toEqual([]);
    expect(app.selectedThinkingLevel).toBe('');
  });

  it('remembers a level and clamps it when the model changes', () => {
    app.setThinkingLevel('high');
    expect(app.selectedThinkingLevel).toBe('high');

    app.selectedModelId = 'plain';
    expect(app.selectedThinkingLevel).toBe('');

    app.selectedModelId = 'thinker';
    expect(app.selectedThinkingLevel).toBe('high');
  });

  it('refuses a level the current model does not advertise', () => {
    app.setThinkingLevel('max');
    expect(app.selectedThinkingLevel).toBe('');
  });

  it('clears a remembered level when Default is chosen', () => {
    app.setThinkingLevel('low');
    expect(app.selectedThinkingLevel).toBe('low');
    app.setThinkingLevel('');
    expect(app.selectedThinkingLevel).toBe('');
    expect(app.thinkingByModel['conn-1:thinker']).toBeUndefined();
  });
});
