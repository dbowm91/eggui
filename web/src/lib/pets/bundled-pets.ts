// The pets that ship with the app.
//
// A sheet is installed by the import script: it writes the PNG and a manifest
// beside it, and the two are found here. Nothing keeps a list of the pets, so
// installing one is a matter of dropping its files in.

import { isPetManifest } from './pet-format';
import type { AtlasSprite } from './sprites';

const manifests = import.meta.glob('./assets/*.json', { eager: true }) as Record<
  string,
  { default: unknown }
>;
const sheets = import.meta.glob('./assets/*.png', {
  eager: true,
  query: '?url',
  import: 'default'
}) as Record<string, string>;

/** The name of a file without its folder or its extension. */
function stem(path: string): string {
  const name = path.split('/').pop() ?? path;
  return name.replace(/\.[^.]+$/, '');
}

/**
 * The pets that ship with the app.
 *
 * A manifest that does not describe a sheet of the right size is ignored
 * rather than drawn: a pet that is drawn from the wrong cells is not the pet
 * the owner installed.
 */
export const BUNDLED_PETS: AtlasSprite[] = Object.entries(manifests)
  .flatMap(([path, module]) => {
    const manifest = module?.default;
    if (!isPetManifest(manifest)) return [];
    const src = sheets[`./assets/${stem(path)}.png`];
    if (!src) return [];
    return [
      {
        kind: 'atlas' as const,
        id: manifest.id,
        name: manifest.name,
        description: manifest.description,
        src,
        origin: 'bundled' as const
      }
    ];
  })
  .sort((left, right) => left.name.localeCompare(right.name));
