// Pets M001: where the panels sit around the pet.
//
// The pet is a fixed point the owner drags anywhere on the screen, so the
// panels around it have to fit wherever it lands. The rules are in this
// order:
//
//   1. The messages go over the pet and the input box goes under it.
//   2. When the pet is too high for the messages to fit over it, the
//      messages go under the pet, above the input box.
//   3. When neither side has room for everything, the panels go over the
//      pet as one block: the messages first, the input box under them.
//
// The layout is a pure function of where the pet is and how big the panels
// are, so the panels never jump around while the pet is being dragged and
// the whole arrangement can be reasoned about in a test.

/** The gap between the pet and the panel beside it. */
export const PET_PANEL_GAP = 10;
/** The height of the window of the bot's chat. */
export const PET_WINDOW_HEIGHT = 260;
/** The smallest the window may become when the screen has no room for it. */
export const PET_WINDOW_MIN_HEIGHT = 140;
/** The height of the list of pets the owner can choose from. */
export const PET_PICKER_HEIGHT = 280;
/** The height of the input box in the dock. */
export const PET_INPUT_HEIGHT = 40;
/** The height of the row of icons in the dock. */
export const PET_ICON_DOCK_HEIGHT = 34;
/** The height of the folded stack of notifications. */
export const PET_ALERT_STACK_HEIGHT = 64;
/** The tallest the list of notifications may become. */
export const PET_ALERT_LIST_HEIGHT = 200;
/** The room kept between a panel and the edge of the screen. */
export const PET_EDGE = 8;
/**
 * The overlap between the pet and the dock.
 *
 * The dock touches the pet rather than sitting a gap below it, so the
 * pointer never crosses an empty strip on the way to the buttons.
 */
export const PET_DOCK_OVERLAP = 2;

export type PetLayout = {
  /** Which edge of the pet the window hangs from. */
  windowAnchor: 'top' | 'bottom';
  /** The gap between the window and that edge of the pet. */
  windowOffset: number;
  /** The height the window is drawn at. */
  windowHeight: number;
  /** The top of the dock, measured from the top of the pet. */
  dockTop: number;
  /** The gap the speech bubble keeps from the pet. */
  bubbleGap: number;
  /**
   * Which side of the pet the speech bubble sits on.
   *
   * The bubble says over the pet's head when there is room for it there, and
   * under the pet when the pet is at the top of the screen.
   */
  bubbleAnchor: 'top' | 'bottom';
};

export type PetLayoutOptions = {
  /** The top edge of the pet, in pixels from the top of the screen. */
  petTop: number;
  /** The size of the pet, in pixels. */
  petSize: number;
  /** The height of the screen. */
  viewportHeight: number;
  /** The height of the dock: the input box is taller than the row of icons. */
  dockHeight: number;
  /** The height the window would like to be, or zero when no window is open. */
  windowHeight: number;
  /** The height of the speech bubble, or zero when the pet has nothing to say. */
  bubbleHeight: number;
};

/**
 * Place the window and the dock around the pet.
 *
 * The window is always the size it asks for unless the screen says
 * otherwise, and the dock sits a gap away from it, so the three of them
 * read as one column of panels with the pet in the middle of them.
 */
export function petLayout(options: PetLayoutOptions): PetLayout {
  const { petTop, petSize, viewportHeight, dockHeight, windowHeight, bubbleHeight } = options;
  const petBottom = petTop + petSize;
  const above = Math.max(0, petTop - PET_EDGE);
  const below = Math.max(0, viewportHeight - petBottom - PET_EDGE);

  if (!windowHeight) {
    // Only the dock is open. It goes under the pet when there is room for
    // it, and over it when the pet is at the bottom of the screen.
    //
    // The bubble says over the pet's head when there is room for it there.
    // A pet at the top of the screen has none, so the bubble goes under the
    // pet and the dock moves down to make room for it.
    const bubbleBelow = bubbleHeight > 0 && above < bubbleHeight + PET_PANEL_GAP;
    const bubbleRoom = bubbleBelow ? bubbleHeight + 2 * PET_PANEL_GAP : 0;
    const under = below - bubbleRoom >= dockHeight + PET_DOCK_OVERLAP;
    return {
      windowAnchor: 'bottom',
      windowOffset: PET_PANEL_GAP,
      windowHeight: 0,
      dockTop: under
        ? petSize - PET_DOCK_OVERLAP + bubbleRoom
        : -(dockHeight + PET_DOCK_OVERLAP),
      bubbleGap: bubbleBelow
        ? PET_PANEL_GAP
        : under ? PET_PANEL_GAP : PET_PANEL_GAP + dockHeight + PET_DOCK_OVERLAP,
      bubbleAnchor: bubbleBelow ? 'bottom' : 'top'
    };
  }

  // 1. The messages over the pet, the input box under it.
  if (above >= windowHeight + PET_PANEL_GAP && below >= dockHeight + PET_DOCK_OVERLAP) {
    return {
      windowAnchor: 'bottom',
      windowOffset: PET_PANEL_GAP,
      windowHeight,
      dockTop: petSize - PET_DOCK_OVERLAP,
      bubbleGap: PET_PANEL_GAP,
      bubbleAnchor: 'top'
    };
  }

  // 2. The pet is too high for the messages to fit over it, so they go
  //    under the pet, above the input box.
  if (below >= windowHeight + 2 * PET_PANEL_GAP + dockHeight) {
    return {
      windowAnchor: 'top',
      windowOffset: PET_PANEL_GAP,
      windowHeight,
      dockTop: petSize + PET_PANEL_GAP + windowHeight + PET_PANEL_GAP,
      bubbleGap: PET_PANEL_GAP,
      bubbleAnchor: 'top'
    };
  }

  // 3. There is no room on either side for all of it, so the panels go over
  //    the pet as one block: the messages, then the input box.
  const room = above - 2 * PET_PANEL_GAP - dockHeight;
  const height = Math.max(PET_WINDOW_MIN_HEIGHT, Math.min(windowHeight, room));
  return {
    windowAnchor: 'bottom',
    windowOffset: PET_PANEL_GAP + dockHeight + PET_PANEL_GAP,
    windowHeight: height,
    dockTop: -(PET_PANEL_GAP + dockHeight),
    bubbleGap: PET_PANEL_GAP + dockHeight + PET_DOCK_OVERLAP,
    bubbleAnchor: 'top'
  };
}
