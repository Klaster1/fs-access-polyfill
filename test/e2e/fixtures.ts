import { existsSync } from 'node:fs';
import { readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { test as base, type BrowserContext, firefox, type Page } from '@playwright/test';
import { EXTENSION_ID, TEST_XPI } from './host.ts';
import { freePort, installAddon } from './install-addon.ts';

const EXTENSION_UUID = 'b1c8c3b4-5a0e-4a63-9a0e-3c9f1f1f7a11';
export const CLICK_LASTS_MS = 1_000;
const SITE = 'https://app.test/';

/** What the user does in the next dialogs. An empty `pick` closes the file dialog. */
type Answers = { pick?: string[]; allow?: boolean };

export class Browser {
  private context: BrowserContext | undefined;
  private readonly profile: string;
  private readonly answers: string;
  readonly folder: string;

  constructor(folder: string) {
    this.folder = folder;
    this.profile = path.join(folder, 'profile');
    this.answers = path.join(folder, 'answers.json');
  }

  async start(): Promise<Page> {
    const port = await freePort();
    this.context = await firefox.launchPersistentContext(this.profile, {
      args: ['-start-debugger-server', String(port)],
      env: { ...process.env, FS_ACCESS_POLYFILL_ANSWERS: this.answers },
      firefoxUserPrefs: {
        'devtools.debugger.prompt-connection': false,
        'devtools.debugger.remote-enabled': true,
        'dom.user_activation.transient.timeout': CLICK_LASTS_MS,
        'extensions.background.idle.timeout': 1_000, // The background script must survive being stopped.
        // Firefox drops a temporary add-on at exit. These keep its data and its address for the next start.
        'extensions.webextensions.keepStorageOnUninstall': true,
        'extensions.webextensions.keepUuidOnUninstall': true,
        'extensions.webextensions.uuids': JSON.stringify({ [EXTENSION_ID]: EXTENSION_UUID }),
      },
    });
    await installAddon(port, TEST_XPI);
    await this.context.route(/^https:\/\/[a-z]+\.test\//, (route) =>
      route.fulfill({
        contentType: 'text/html',
        body: '<!doctype html><button>Run</button>',
        headers: route.request().url().endsWith('/sandboxed')
          ? { 'Content-Security-Policy': 'sandbox allow-scripts' }
          : {},
      }),
    );
    return this.open(SITE);
  }

  /** Reloads until the extension has found the companion and added its scripts to pages. */
  async open(url: string): Promise<Page> {
    const page = await this.context!.newPage();
    await base
      .expect(async () => {
        await page.goto(url);
        base.expect(await page.evaluate(() => 'showOpenFilePicker' in window)).toBe(true);
      })
      .toPass({ timeout: 10_000 });
    return page;
  }

  async stop(): Promise<void> {
    await this.context?.close();
    this.context = undefined;
  }

  answer(answers: Answers): Promise<void> {
    return writeFile(this.answers, JSON.stringify(answers));
  }

  async dialogs(): Promise<Record<string, unknown>[]> {
    const log = `${this.answers}.log`;
    if (!existsSync(log)) return [];
    return (await readFile(log, 'utf8'))
      .trim()
      .split('\n')
      .map((line) => JSON.parse(line));
  }

  path(name: string): string {
    return path.join(this.folder, name);
  }
}

export const test = base.extend<{ session: Browser; site: Page }>({
  session: async ({}, use, testInfo) => {
    const browser = new Browser(testInfo.outputPath());
    await use(browser);
    await browser.stop();
  },
  site: async ({ session }, use) => {
    await use(await session.start());
  },
});
export { expect } from '@playwright/test';
