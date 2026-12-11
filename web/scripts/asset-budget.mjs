import { readdir, readFile } from 'node:fs/promises';
import { basename, dirname, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const webRoot = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const distRoot = join(webRoot, 'dist');
const MB = 1_000_000;
// H010: the owner raised the limits on 2026-12-11 rather than shrink the
// referenced pet images, so these are ceilings that stop silent growth, not
// headroom. The tree sat at 19.01 MB when they were raised.
const budgets = { total: 20 * MB, javascript: 3 * MB, singleAsset: 4 * MB };

async function listFiles(directory) {
  const entries = await readdir(directory, { withFileTypes: true });
  const files = [];
  for (const entry of entries) {
    const path = join(directory, entry.name);
    if (entry.isDirectory()) files.push(...await listFiles(path));
    else if (entry.isFile()) files.push(path);
  }
  return files;
}

function displayMb(bytes) {
  return (bytes / MB).toFixed(2) + ' MB';
}

function toPosix(path) {
  return path.split(sep).join('/');
}

let paths;
try {
  paths = await listFiles(distRoot);
} catch (error) {
  console.error('Asset budget: cannot read ' + distRoot + ': ' + error.message);
  process.exitCode = 1;
}

if (paths) {
  const assets = await Promise.all(paths.map(async (path) => ({
    path: toPosix(relative(distRoot, path)),
    bytes: (await readFile(path)).byteLength,
    absolutePath: path,
  })));
  const totalBytes = assets.reduce((sum, asset) => sum + asset.bytes, 0);
  const javascriptAssets = assets.filter(({ path }) => /\.m?js$/i.test(path));
  const javascriptBytes = javascriptAssets.reduce((sum, asset) => sum + asset.bytes, 0);
  const largest = [...assets].sort((a, b) => b.bytes - a.bytes);
  const referenceSources = await Promise.all(
    assets
      .filter(({ path }) => /\.(?:html?|m?js|css|json|webmanifest|txt|svg)$/i.test(path))
      .map(async (asset) => ({
        path: asset.path,
        content: await readFile(asset.absolutePath, 'utf8').catch(() => ''),
      })),
  );
  const isReferenced = (asset) => {
    const encodedPath = encodeURI(asset.path);
    const name = basename(asset.path);
    return referenceSources.some((source) => source.path !== asset.path && (
      source.content.includes(asset.path)
      || source.content.includes(encodedPath)
      || source.content.includes(name)
    ));
  };

  console.log('Dist: ' + totalBytes.toLocaleString('en-US') + ' bytes (' + displayMb(totalBytes) + ') across ' + assets.length + ' files');
  console.log('JavaScript: ' + javascriptBytes.toLocaleString('en-US') + ' bytes (' + displayMb(javascriptBytes) + ') across ' + javascriptAssets.length + ' files');
  console.log('Budgets: total ' + displayMb(budgets.total) + ', JavaScript ' + displayMb(budgets.javascript) + ', single asset ' + displayMb(budgets.singleAsset) + ' (decimal MB)');
  console.log('Largest assets (build-output reference audit):');
  console.log('bytes\treferenced\tfile');
  for (const asset of largest.slice(0, 12)) {
    console.log(asset.bytes.toLocaleString('en-US') + '\t' + (isReferenced(asset) ? 'yes' : 'no') + '\t' + asset.path);
  }

  const failures = [];
  if (totalBytes > budgets.total) {
    failures.push('total ' + displayMb(totalBytes) + ' exceeds ' + displayMb(budgets.total) + '; largest contributors: ' + largest.slice(0, 5).map((asset) => asset.path).join(', '));
  }
  if (javascriptBytes > budgets.javascript) {
    failures.push('JavaScript ' + displayMb(javascriptBytes) + ' exceeds ' + displayMb(budgets.javascript) + '; files: ' + javascriptAssets.map((asset) => asset.path).join(', '));
  }
  for (const asset of largest.filter(({ bytes }) => bytes > budgets.singleAsset)) {
    failures.push(asset.path + ' is ' + displayMb(asset.bytes) + ', above the single-asset limit of ' + displayMb(budgets.singleAsset));
  }

  if (failures.length) {
    console.error('Asset budget FAILED:');
    for (const failure of failures) console.error('- ' + failure);
    process.exitCode = 1;
  } else {
    console.log('Asset budget PASSED.');
  }
}
