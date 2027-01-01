import { execFile } from 'node:child_process';
import { mkdir, rm, writeFile } from 'node:fs/promises';
import { homedir } from 'node:os';
import path from 'node:path';
import { promisify } from 'node:util';
import extensionManifest from '../../extension/manifest.json' with { type: 'json' };

const run = promisify(execFile);
const root = path.join(import.meta.dirname, '../..');
const windows = process.platform === 'win32';

// The tests use their own host name, so they leave an installed companion alone.
export const TEST_HOST = 'fs_access_polyfill_test';
export const TEST_XPI = path.join(root, 'dist/test/extension.xpi');
export const EXTENSION_ID = extensionManifest.browser_specific_settings.gecko.id;

const REGISTRY_KEY = `HKCU\\Software\\Mozilla\\NativeMessagingHosts\\${TEST_HOST}`;
const MANIFEST_FOLDER = {
  win32: path.join(root, 'dist/test'),
  darwin: path.join(homedir(), 'Library/Application Support/Mozilla/NativeMessagingHosts'),
  linux: path.join(homedir(), '.mozilla/native-messaging-hosts'),
}[process.platform as 'win32' | 'darwin' | 'linux'];
const manifestPath = path.join(MANIFEST_FOLDER, `${TEST_HOST}.json`);

export const registerHost = async (): Promise<void> => {
  const manifest = {
    name: TEST_HOST,
    description: 'FS Access Polyfill tests',
    path: path.join(root, `companion/target/e2e/debug/fs-access-polyfill${windows ? '.exe' : ''}`),
    type: 'stdio',
    allowed_extensions: [EXTENSION_ID],
  };
  await mkdir(MANIFEST_FOLDER, { recursive: true });
  await writeFile(manifestPath, JSON.stringify(manifest));
  if (windows) await run('reg', ['add', REGISTRY_KEY, '/ve', '/d', manifestPath, '/f'], { windowsHide: true });
};

export const unregisterHost = async (): Promise<void> => {
  await rm(manifestPath, { force: true });
  if (windows) await run('reg', ['delete', REGISTRY_KEY, '/f'], { windowsHide: true });
};
