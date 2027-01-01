import path from 'node:path';
import { expect, type Page, test } from '@playwright/test';
import type { CompanionStatus } from '../../extension/src/companion.ts';
import type { LinkedFile } from '../../extension/src/linked-files.ts';

const EXTENSION = path.join(import.meta.dirname, '../../dist/test/extension');

/** Playwright can't open `moz-extension:` pages, so the popup runs as a web page with a stand-in for the browser. */
const openPopup = async (
  page: Page,
  status: CompanionStatus,
  { files = {}, os = 'win' }: { files?: Record<string, LinkedFile>; os?: string } = {},
) => {
  await page.addInitScript(
    ([status, files, os]) => {
      const store: Record<string, unknown> = files;
      let onChanged = () => {};
      const local = {
        get: async () => structuredClone(store),
        set: async (items: object) => {
          Object.assign(store, items);
          onChanged();
        },
        onChanged: { addListener: (listener: () => void) => (onChanged = listener) },
      };
      const runtime = { sendMessage: async () => status, getPlatformInfo: async () => ({ os }) };
      Object.assign(window, { store, browser: { runtime, storage: { local } } });
    },
    [status, files, os] as const,
  );
  await page.route('https://popup.test/**', (route) =>
    route.fulfill({ path: path.join(EXTENSION, new URL(route.request().url()).pathname) }),
  );
  await page.setViewportSize({ width: 400, height: 420 });
  await page.goto('https://popup.test/popup.html');
};

const file = (origin: string, name: string, access: LinkedFile['access']): LinkedFile => ({
  origin,
  name,
  access,
  path: `C:\\Users\\me\\${name}`,
});

test('without a companion, the popup explains the setup', async ({ page }) => {
  await openPopup(page, 'missing');
  await expect(page.getByText('Firefox needs a small companion program')).toBeVisible();
  await expect(page.getByRole('link', { name: 'Download the companion' })).toBeVisible();
  await page.getByRole('button', { name: 'Check again' }).click();
  await expect(page.getByRole('status')).toHaveText('The companion is not installed yet.');
});

for (const [os, name] of [
  ['mac', 'macos'],
  ['linux', 'linux'],
]) {
  test(`on ${name}, the setup is a command for the terminal`, async ({ page }) => {
    await openPopup(page, 'missing', { os });
    await expect(page.getByRole('link', { name: 'Download the companion' })).toBeHidden();
    await expect(page.getByText(`fs-access-polyfill-${name}.tar.gz`)).toBeVisible();
  });
}

test('the popup lists the files of each site and removes the access', async ({ page }) => {
  const files = {
    'file:1': file('https://b.test', 'timer-data.json', 'readwrite'),
    'file:2': file('https://a.test', 'notes.txt', 'read'),
    'file:3': file('https://a.test', 'removed.txt', 'none'),
  };
  await openPopup(page, 'ready', { files });
  await expect(page.getByRole('heading', { level: 2 })).toHaveText(['https://a.test', 'https://b.test']);
  await expect(page.getByRole('listitem')).toHaveCount(2);
  await expect(page.getByRole('listitem').filter({ hasText: 'timer-data.json' })).toContainText('Can open and save');

  await page.getByRole('button', { name: 'Remove access to timer-data.json' }).click();
  await expect(page.getByRole('heading', { level: 2 })).toHaveText(['https://a.test']);
  await page.getByRole('button', { name: 'Remove access to notes.txt' }).click();
  await expect(page.getByText('No site can use your files.')).toBeVisible();
  const access = await page.evaluate(
    () => (window as unknown as { store: Record<string, LinkedFile> }).store['file:1'],
  );
  expect(access).toMatchObject({ access: 'none', path: 'C:\\Users\\me\\timer-data.json' });
});
