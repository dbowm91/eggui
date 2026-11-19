#!/usr/bin/env node
// Install a pet sheet into the app.
//
// A pet made with ChatGPT arrives as a folder: a sprite sheet, a manifest and
// a pile of previews. This script takes that folder and installs the sheet as
// a pet that ships with the app, so a bundled pet and an uploaded one are
// drawn by the same code.
//
//   node scripts/import-pet.mjs <folder> [--name <name>] [--id <id>]
//                               [--manifest <pet_request.json>]
//
// The sheet is checked against the format before it is installed. A picture
// that is not a sheet of the right size would be drawn from the wrong cells,
// and a pet that is drawn wrongly is worse than a pet that is missing.

import { copyFile, mkdir, readdir, readFile, writeFile } from 'node:fs/promises';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const ASSETS = join(ROOT, 'web/src/lib/pets/assets');

// The atlas format: the size of the sheet, and of one cell of it.
const SPRITE_VERSION = 2;
const COLUMNS = 8;
const ROWS = 11;
const CELL_WIDTH = 192;
const CELL_HEIGHT = 208;
const WIDTH = COLUMNS * CELL_WIDTH;
const HEIGHT = ROWS * CELL_HEIGHT;

/** The size of a PNG, read from its header. */
async function pngSize(path) {
  const handle = await readFile(path);
  const signature = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  if (handle.length < 24 || !handle.subarray(0, 8).equals(signature)) return null;
  if (handle.subarray(12, 16).toString('ascii') !== 'IHDR') return null;
  return { width: handle.readUInt32BE(16), height: handle.readUInt32BE(20) };
}

/**
 * The sheet in a folder.
 *
 * A folder holds previews as well as the sheet, so the sheet is the picture
 * that is the right size. The name is only a hint: the size is the truth.
 */
async function findSheet(folder) {
  const names = await readdir(folder);
  const pictures = names.filter(name => name.toLowerCase().endsWith('.png'));
  for (const name of pictures.sort((left, right) => {
    const leftSheet = left.includes('spritesheet') ? 0 : 1;
    const rightSheet = right.includes('spritesheet') ? 0 : 1;
    return leftSheet - rightSheet || left.localeCompare(right);
  })) {
    const path = join(folder, name);
    const size = await pngSize(path);
    if (size && size.width === WIDTH && size.height === HEIGHT) {
      return { name, path };
    }
  }
  return null;
}

/** The manifest a ChatGPT pet carries, when it has one. */
async function readRequest(folder, explicit) {
  const candidates = explicit
    ? [explicit]
    : (await readdir(folder)).filter(entry => entry.toLowerCase() === 'pet_request.json');
  for (const candidate of candidates) {
    try {
      return JSON.parse(await readFile(resolve(folder, candidate), 'utf8'));
    } catch {
      // A manifest that cannot be read is not a reason to refuse the sheet:
      // the sheet carries the art, and the name is only a label.
      return null;
    }
  }
  return null;
}

/** The folder names that say nothing about which pet this is. */
const GENERIC = new Set(['output', 'outputs', 'pet', 'pets', 'work', 'run', 'final']);

/** A name that is safe to use as a file name and as an id. */
function slug(value) {
  return String(value)
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 48);
}

/** A name to show the owner, when all there is to go on is an id. */
function title(value) {
  return String(value)
    .replace(/[-_]+/g, ' ')
    .replace(/\b\w/g, letter => letter.toUpperCase());
}

function fail(message) {
  process.stderr.write(`import-pet: ${message}\n`);
  process.exit(1);
}

async function main() {
  const args = process.argv.slice(2);
  let folder = null;
  let name = null;
  let id = null;
  let manifest = null;
  for (let index = 0; index < args.length; index += 1) {
    const arg = args[index];
    if (arg === '--name') {
      name = args[index + 1] ?? null;
      index += 1;
    } else if (arg === '--id') {
      id = args[index + 1] ?? null;
      index += 1;
    } else if (arg === '--manifest') {
      manifest = args[index + 1] ?? null;
      index += 1;
    } else if (!folder) {
      folder = arg;
    }
  }
  if (!folder) {
    fail('usage: import-pet.mjs <folder> [--name <name>] [--id <id>] [--manifest <file>]');
  }

  const source = resolve(process.cwd(), folder);
  let entries;
  try {
    entries = await readdir(source);
  } catch {
    fail(`${source} is not a folder.`);
  }
  if (!entries.length) fail(`${source} is empty.`);

  const sheet = await findSheet(source);
  if (!sheet) {
    fail(
      `no sheet of ${WIDTH}x${HEIGHT} pixels in ${source}. ` +
        'A pet made with ChatGPT keeps its sprite sheet in that size.'
    );
  }

  const request = await readRequest(source, manifest);
  // The folder a pet was made in is named after the pet, so it is the best
  // name there is when the folder says something about the pet at all.
  const folderName = basename(source);
  const folderLabel = GENERIC.has(folderName.toLowerCase()) ? null : folderName;
  const label = name ?? request?.display_name ?? (folderLabel ? title(folderLabel) : null);
  const petId =
    id ??
    request?.pet_id ??
    folderLabel ??
    sheet.name.replace(/\.png$/i, '').replace(/-?spritesheet$/i, '');
  const petSlug = slug(petId);
  if (!petSlug) fail('the pet has no name, so it has no id. Pass --name.');

  await mkdir(ASSETS, { recursive: true });
  const sheetPath = join(ASSETS, `${petSlug}.png`);
  const manifestPath = join(ASSETS, `${petSlug}.json`);
  await copyFile(sheet.path, sheetPath);

  const written = {
    id: petSlug,
    name: label ?? petSlug,
    description: typeof request?.description === 'string' ? request.description : '',
    sprite_version_number: SPRITE_VERSION,
    atlas: {
      columns: COLUMNS,
      rows: ROWS,
      cell_width: CELL_WIDTH,
      cell_height: CELL_HEIGHT,
      width: WIDTH,
      height: HEIGHT
    }
  };
  await writeFile(manifestPath, `${JSON.stringify(written, null, 2)}\n`, 'utf8');

  process.stdout.write(
    `Installed the pet "${written.name}" (${petSlug}).\n` +
      `  sheet    ${sheetPath}\n` +
      `  manifest ${manifestPath}\n` +
      'Rebuild the web app to see it in the pet menu.\n'
  );
}

main().catch(error => fail(error?.message ?? String(error)));
