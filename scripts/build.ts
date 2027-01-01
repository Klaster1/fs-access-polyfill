import { execFileSync } from 'node:child_process';
import { cp, mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { build } from 'rolldown';

// "--test" packs a copy for the browser tests, with the name of their own companion.
const isTest = process.argv.includes('--test');
const root = path.join(import.meta.dirname, '..');
const source = path.join(root, 'extension');
const output = path.join(root, isTest ? 'dist/test/extension' : 'dist/extension');

const readJson = async (file: string) => JSON.parse(await readFile(file, 'utf8'));

await rm(output, { recursive: true, force: true });
await mkdir(output, { recursive: true });
await cp(path.join(source, 'static'), output, { recursive: true });

const { version } = await readJson(path.join(root, 'package.json'));
const manifest = await readJson(path.join(source, 'manifest.json'));
await writeFile(path.join(output, 'manifest.json'), JSON.stringify({ ...manifest, version }, null, 2));

// A content script can't import files, so each script becomes one file.
await build(
  ['background', 'bridge', 'page', 'popup'].map((name) => ({
    input: path.join(source, `src/${name}.ts`),
    platform: 'browser' as const,
    transform: {
      target: `firefox${parseInt(manifest.browser_specific_settings.gecko.strict_min_version)}`,
      define: { HOST: JSON.stringify(isTest ? 'fs_access_polyfill_test' : 'fs_access_polyfill') },
    },
    output: { file: path.join(output, `${name}.js`), format: 'iife' as const },
  })),
);

if (isTest) {
  const webExt = path.join(root, 'node_modules/web-ext/bin/web-ext.js');
  const args = ['build', '--source-dir', output, '--artifacts-dir', path.join(root, 'dist/test')];
  execFileSync(process.execPath, [webExt, ...args, '--filename', 'extension.xpi', '--overwrite-dest'], {
    windowsHide: true,
  });
}
