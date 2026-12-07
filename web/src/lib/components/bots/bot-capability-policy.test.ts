import { describe, expect, it } from 'vitest';
import {
  ALLOW_UNAVAILABLE_REASON,
  explanationFor,
  mergePolicyEntries,
  optimisticPolicyMode,
  POLICY_MODES
} from '../../bot-capability-policy';

describe('bot capability policy', () => {
  it('keeps the three modes in the order the panel shows them', () => {
    expect(POLICY_MODES).toEqual(['allow', 'ask', 'block']);
  });

  it('defaults a granted capability to ask and an ungranted one to block', () => {
    const entries = mergePolicyEntries(
      [
        { capability: 'mcp_tool:srv:read', capability_class: 'third_leg', granted: true },
        { capability: 'mcp_tool:srv:write', capability_class: 'third_leg', granted: false }
      ],
      []
    );
    expect(entries.map(entry => entry.mode)).toEqual(['ask', 'block']);
    expect(entries.every(entry => entry.allow_available === false)).toBe(true);
  });

  it('takes the server mode, the class and the allow reason from the server', () => {
    const entries = mergePolicyEntries(
      [{ capability: 'mcp_tool:srv:read', capability_class: 'third_leg', granted: true }],
      [
        {
          capability: 'mcp_tool:srv:read',
          capability_class: 'third_leg',
          granted: true,
          mode: 'block',
          allow_available: false,
          allow_disabled_reason: 'It is a third-leg action.',
          updated_at_ms: 7
        }
      ]
    );
    expect(entries[0].mode).toBe('block');
    expect(entries[0].allow_disabled_reason).toBe('It is a third-leg action.');
    expect(entries[0].updated_at_ms).toBe(7);
  });

  it('lists a capability only the server knows, so a blocked row stays visible', () => {
    const entries = mergePolicyEntries([], [
      {
        capability: 'mcp_tool:srv:gone',
        capability_class: 'third_leg',
        granted: false,
        mode: 'block',
        allow_available: false,
        allow_disabled_reason: null,
        updated_at_ms: null
      }
    ]);
    expect(entries.map(entry => entry.capability)).toEqual(['mcp_tool:srv:gone']);
    expect(entries[0].mode).toBe('block');
    expect(entries[0].allow_disabled_reason).toBe(ALLOW_UNAVAILABLE_REASON);
  });

  it('changes one row optimistically and leaves the others alone', () => {
    const entries = mergePolicyEntries(
      [
        { capability: 'mcp_tool:srv:a', capability_class: 'third_leg', granted: true },
        { capability: 'mcp_tool:srv:b', capability_class: 'third_leg', granted: true }
      ],
      []
    );
    const next = optimisticPolicyMode(entries, 'mcp_tool:srv:a', 'block');
    expect(next[0].mode).toBe('block');
    expect(next[1].mode).toBe('ask');
    expect(entries[0].mode).toBe('ask');
  });

  it('says what each mode still requires', () => {
    expect(explanationFor('allow')).toContain('one-time approval');
    expect(explanationFor('ask')).toContain('single-use approval');
    expect(explanationFor('block')).toContain('refused');
  });
});
