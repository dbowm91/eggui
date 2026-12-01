// Pets M001: the art a pet is drawn from.
//
// A pet is one kind of thing: a sheet. One PNG in the atlas format, with a
// row per animation. The format is the one a pet made with ChatGPT arrives
// in, so a pet is imported as it was drawn rather than redrawn.
//
// The art is local: a pet is a companion the owner keeps, not a model
// artefact, so the sheet and the binding that ties a pet to a bot both live
// with the owner.

export type PetSprite = {
  id: string;
  name: string;
  description: string;
  /** Where the sheet is fetched from. */
  src: string;
  /** Whether the sheet ships with the app or the owner brought it. */
  origin: 'bundled' | 'uploaded';
};
