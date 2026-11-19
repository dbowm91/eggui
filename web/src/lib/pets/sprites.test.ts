import { describe, expect, it } from 'vitest';
import { chickenTopHat, PET_SPRITES, petSprite, spriteRects } from './sprites';

describe('pet sprites', () => {
  it('every frame is a grid of the sprite size', () => {
    for (const sprite of PET_SPRITES) {
      expect(sprite.frames.length).toBeGreaterThan(0);
      for (const frame of sprite.frames) {
        expect(frame.length).toBe(sprite.height);
        for (const row of frame) {
          expect(row.length).toBe(sprite.width);
        }
      }
    }
  });

  it('every pixel is either transparent or a colour of the palette', () => {
    for (const sprite of PET_SPRITES) {
      for (const frame of sprite.frames) {
        for (const row of frame) {
          for (const key of row) {
            if (key === '.') continue;
            expect(Object.keys(sprite.palette)).toContain(key);
          }
        }
      }
    }
  });

  it('the chicken wears a top hat', () => {
    const hat = chickenTopHat.frames[0].slice(0, 4).join('');
    expect(hat).toContain('k');
    expect(chickenTopHat.frames[0][2]).toContain('w');
  });

  it('a run of one colour becomes one rectangle', () => {
    const rects = spriteRects(chickenTopHat, 0);
    expect(rects.length).toBeLessThan(chickenTopHat.width * chickenTopHat.height);
    const crown = rects.find(rect => rect.y === 0 && rect.x === 6);
    expect(crown?.width).toBe(4);
    expect(crown?.color).toBe(chickenTopHat.palette.k);
  });

  it('the blink frame has no eyes and the talk frame has an open beak', () => {
    const [idle, blink, talk] = chickenTopHat.frames;
    expect(blink[7]).not.toBe(idle[7]);
    expect(talk[9]).not.toBe(idle[9]);
  });

  it('an unknown sprite falls back to the starter pet', () => {
    expect(petSprite('missing').id).toBe(chickenTopHat.id);
    expect(petSprite(null).id).toBe(chickenTopHat.id);
  });
});
