import { spawnSync } from 'node:child_process';
import { mkdirSync, readFileSync, rmSync } from 'node:fs';
import { resolve } from 'node:path';

const root = process.cwd();
const schema = resolve(root, '../schema/client-api.schema.json');
const checkedIn = resolve(root, 'src/lib/client-api.generated.ts');
const target = resolve(root, '../target');
const temporary = resolve(target, 'client-api-generated-' + process.pid + '.ts');
const write = process.argv.includes('--write');
const output = write ? checkedIn : temporary;
const emitter = resolve(root, 'node_modules/.bin/json2ts');
let exitCode = 0;

try {
  mkdirSync(target, { recursive: true });
  const result = spawnSync(emitter, [
    '-i', schema,
    '-o', output,
    '--unknownAny',
    '--unreachableDefinitions'
  ], { stdio: 'inherit' });
  if (result.error) throw result.error;
  if (result.status !== 0) {
    exitCode = result.status ?? 1;
  } else if (!write) {
    const expected = readFileSync(checkedIn, 'utf8');
    const generated = readFileSync(temporary, 'utf8');
    if (generated !== expected) {
      console.error('Generated API types differ from the checked-in file. Run npm run generate:client-api-types.');
      exitCode = 1;
    }
  }
} catch (error) {
  console.error(error);
  exitCode = 1;
} finally {
  if (!write) rmSync(temporary, { force: true });
}

process.exitCode = exitCode;
