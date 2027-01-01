import { build } from 'esbuild';
import { execFileSync } from 'node:child_process';
import { cp, mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import path from 'node:path';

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

await build({
  entryPoints: ['background', 'bridge', 'page', 'popup'].map((name) => path.join(source, `src/${name}.ts`)),
  outdir: output,
  bundle: true,
  format: 'iife',
  target: `firefox${parseInt(manifest.browser_specific_settings.gecko.strict_min_version)}`,
  define: { HOST: JSON.stringify(isTest ? 'fs_access_polyfill_test' : 'fs_access_polyfill') },
});

if (isTest) {
  const webExt = path.join(root, 'node_modules/web-ext/bin/web-ext.js');
  const args = ['build', '--source-dir', output, '--artifacts-dir', path.join(root, 'dist/test')];
  execFileSync(process.execPath, [webExt, ...args, '--filename', 'extension.xpi', '--overwrite-dest'], {
    windowsHide: true,
  });
}
