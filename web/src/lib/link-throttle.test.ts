import { describe, expect, it } from 'vitest';
import { LinkThrottle } from './link-throttle';

function clock(start = 1_000) {
  let current = start;
  return {
    now: () => current,
    advance: (ms: number) => {
      current += ms;
    }
  };
}

describe('LinkThrottle', () => {
  it('allows five opens in a minute and refuses the sixth', () => {
    const time = clock();
    const throttle = new LinkThrottle({ now: time.now });

    for (let index = 0; index < 5; index += 1) {
      expect(throttle.allow('widget-a', 'https://example.com')).toBe(true);
    }
    expect(throttle.allow('widget-a', 'https://example.com')).toBe(false);
    expect(throttle.count('widget-a')).toBe(5);
  });

  it('recovers after the rolling window', () => {
    const time = clock();
    const throttle = new LinkThrottle({ now: time.now });

    for (let index = 0; index < 5; index += 1) {
      throttle.allow('widget-a', 'https://example.com');
    }
    expect(throttle.allow('widget-a', 'https://example.com')).toBe(false);

    time.advance(60_001);
    expect(throttle.count('widget-a')).toBe(0);
    expect(throttle.allow('widget-a', 'https://example.com')).toBe(true);
  });

  it('isolates the budget per widget', () => {
    const time = clock();
    const throttle = new LinkThrottle({ now: time.now });

    for (let index = 0; index < 5; index += 1) {
      throttle.allow('widget-a', 'https://example.com');
    }
    expect(throttle.allow('widget-a', 'https://example.com')).toBe(false);
    expect(throttle.allow('widget-b', 'https://example.com')).toBe(true);
  });

  it('tracks origins separately per widget', () => {
    const time = clock();
    const throttle = new LinkThrottle({ now: time.now });

    throttle.allow('widget-a', 'https://one.example');
    throttle.allow('widget-a', 'https://one.example');
    throttle.allow('widget-a', 'https://two.example');
    throttle.allow('widget-b', 'https://one.example');

    expect(throttle.originCount('widget-a', 'https://one.example')).toBe(2);
    expect(throttle.originCount('widget-a', 'https://two.example')).toBe(1);
    expect(throttle.originCount('widget-b', 'https://one.example')).toBe(1);
    expect(throttle.originCount('widget-b', 'https://two.example')).toBe(0);
  });

  it('supports a custom limit and resets cleanly', () => {
    const time = clock();
    const throttle = new LinkThrottle({ limit: 2, windowMs: 30_000, now: time.now });

    expect(throttle.allow('widget-a', 'https://example.com')).toBe(true);
    expect(throttle.allow('widget-a', 'https://example.com')).toBe(true);
    expect(throttle.allow('widget-a', 'https://example.com')).toBe(false);

    throttle.reset();
    expect(throttle.count('widget-a')).toBe(0);
    expect(throttle.allow('widget-a', 'https://example.com')).toBe(true);
  });
});
