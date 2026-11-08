import { describe, expect, it } from 'vitest';
import { sha256Hex } from './sha256';

describe('synchronous sha256', () => {
  it('matches known vectors', () => {
    expect(sha256Hex('')).toBe('e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855');
    expect(sha256Hex('abc')).toBe('ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad');
    expect(sha256Hex('The quick brown fox jumps over the lazy dog')).toBe(
      'd7a8fbb307d7809469ca9abcb0082e4f8d5651e46d3cdb762d02d0bf37c9e592'
    );
  });

  it('handles multi-block and non-ASCII input deterministically', () => {
    const value = 'λ'.repeat(200);
    expect(sha256Hex(value)).toBe(sha256Hex(value));
    expect(sha256Hex(value)).toHaveLength(64);
    expect(sha256Hex(value)).not.toBe(sha256Hex(`${value}!`));
  });
});
