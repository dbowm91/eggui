import { describe, expect, it } from 'vitest';
import {
  PET_ICON_DOCK_HEIGHT,
  PET_INPUT_HEIGHT,
  PET_PANEL_GAP,
  PET_WINDOW_HEIGHT,
  petLayout
} from './pet-layout';

/** Where the window sits on the screen, in pixels from the top. */
function windowTop(layout: ReturnType<typeof petLayout>, petTop: number, petSize: number): number {
  return layout.windowAnchor === 'bottom'
    ? petTop + petSize + layout.windowOffset - layout.windowHeight
    : petTop + petSize + layout.windowOffset;
}

describe('pet layout', () => {
  it('puts the messages over the pet and the input box under it', () => {
    const petTop = 500;
    const layout = petLayout({
      petTop,
      petSize: 72,
      viewportHeight: 800,
      dockHeight: PET_INPUT_HEIGHT,
      windowHeight: PET_WINDOW_HEIGHT
    });
    // The messages hang over the pet, clear of its head.
    expect(layout.windowAnchor).toBe('bottom');
    expect(windowTop(layout, petTop, 72)).toBe(500 + 72 + PET_PANEL_GAP - PET_WINDOW_HEIGHT);
    expect(windowTop(layout, petTop, 72)).toBeGreaterThan(0);
    // The input box sits under the pet, touching it.
    expect(layout.dockTop).toBe(72 - 2);
  });

  it('puts the messages under the pet when the pet is too high for them', () => {
    const petTop = 96;
    const layout = petLayout({
      petTop,
      petSize: 72,
      viewportHeight: 800,
      dockHeight: PET_INPUT_HEIGHT,
      windowHeight: PET_WINDOW_HEIGHT
    });
    // The messages go under the pet, and the input box under them.
    expect(layout.windowAnchor).toBe('top');
    expect(windowTop(layout, petTop, 72)).toBe(96 + 72 + PET_PANEL_GAP);
    expect(layout.dockTop).toBe(72 + PET_PANEL_GAP + PET_WINDOW_HEIGHT + PET_PANEL_GAP);
    // The whole column still fits on the screen.
    expect(layout.dockTop + PET_INPUT_HEIGHT).toBeLessThan(800);
  });

  it('keeps every panel on the screen when the pet is at the bottom', () => {
    const petTop = 800 - 72;
    const layout = petLayout({
      petTop,
      petSize: 72,
      viewportHeight: 800,
      dockHeight: PET_INPUT_HEIGHT,
      windowHeight: PET_WINDOW_HEIGHT
    });
    // There is no room under the pet, so the panels go over it as one block.
    expect(layout.windowAnchor).toBe('bottom');
    expect(windowTop(layout, petTop, 72)).toBeGreaterThanOrEqual(0);
    expect(layout.dockTop).toBe(-(PET_PANEL_GAP + PET_INPUT_HEIGHT));
  });

  it('puts the dock under the pet, and over it when there is no room', () => {
    const middle = petLayout({
      petTop: 400,
      petSize: 72,
      viewportHeight: 800,
      dockHeight: PET_ICON_DOCK_HEIGHT,
      windowHeight: 0
    });
    expect(middle.dockTop).toBe(72 - 2);

    const bottom = petLayout({
      petTop: 800 - 72,
      petSize: 72,
      viewportHeight: 800,
      dockHeight: PET_ICON_DOCK_HEIGHT,
      windowHeight: 0
    });
    expect(bottom.dockTop).toBe(-(PET_ICON_DOCK_HEIGHT + 2));
    // The speech bubble steps over the dock.
    expect(bottom.bubbleGap).toBeGreaterThan(middle.bubbleGap);
  });
});
