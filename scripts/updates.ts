// Writes the file that Firefox reads to find a new version of the extension (`update_url` in the manifest).
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import manifest from '../extension/manifest.json' with { type: 'json' };

const root = path.join(import.meta.dirname, '..');
const { version } = JSON.parse(await readFile(path.join(root, 'package.json'), 'utf8'));
const updates = {
  addons: {
    [manifest.browser_specific_settings.gecko.id]: {
      updates: [
        { version, update_link: `${manifest.homepage_url}/releases/download/v${version}/fs-access-polyfill.xpi` },
      ],
    },
  },
};
await mkdir(path.join(root, 'dist'), { recursive: true });
await writeFile(path.join(root, 'dist/updates.json'), JSON.stringify(updates, null, 2));
