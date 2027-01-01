import { existsSync } from 'node:fs';
import { readFile, rm, stat, writeFile } from 'node:fs/promises';
import type { Page } from '@playwright/test';
import { CONNECT_EVENT } from '../../extension/src/messages.ts';
import { CLICK_LASTS_MS, expect, test } from './fixtures.ts';

declare global {
  interface Window {
    showOpenFilePicker(options?: object): Promise<FileSystemFileHandle[]>;
    showSaveFilePicker(options?: object): Promise<FileSystemFileHandle>;
    handle: FileSystemFileHandle;
  }
  interface FileSystemHandle {
    queryPermission(descriptor?: { mode: string }): Promise<string>;
    requestPermission(descriptor?: { mode: string }): Promise<string>;
  }
}

/** Calls a picker from a real click. Returns `ok` or the name of the error. */
const pick = async (page: Page, kind: 'open' | 'save', options: object = {}): Promise<string> => {
  await page.evaluate(
    ([kind, options]) => {
      const button = document.querySelector('button')!;
      button.onclick = async () => {
        button.onclick = null;
        delete button.dataset.result;
        try {
          window.handle =
            kind === 'open' ? (await window.showOpenFilePicker(options))[0]! : await window.showSaveFilePicker(options);
          button.dataset.result = 'ok';
        } catch (error) {
          button.dataset.result = (error as Error).name;
        }
      };
    },
    [kind, options] as const,
  );
  await page.locator('button').click();
  await expect(page.locator('button')).toHaveAttribute('data-result', /./);
  return (await page.locator('button').getAttribute('data-result'))!;
};

const write = (page: Page, text: string) =>
  page.evaluate(async (text) => {
    try {
      const writable = await window.handle.createWritable();
      await writable.write(text);
      await writable.close();
      return 'ok';
    } catch (error) {
      return (error as Error).name;
    }
  }, text);

const read = (page: Page) =>
  page.evaluate(async () => {
    try {
      return await (await window.handle.getFile()).text();
    } catch (error) {
      return (error as Error).name;
    }
  });

const permission = (page: Page, mode: 'read' | 'readwrite') =>
  page.evaluate((mode) => window.handle.queryPermission({ mode }), mode);

/** Puts the handle in IndexedDB, as a web app does to find its file again. */
const store = (page: Page) =>
  page.evaluate(async () => {
    const open = indexedDB.open('app', 1);
    open.onupgradeneeded = () => open.result.createObjectStore('handles');
    await new Promise((resolve) => (open.onsuccess = resolve));
    const transaction = open.result.transaction('handles', 'readwrite');
    transaction.objectStore('handles').put(window.handle, 'file');
    await new Promise((resolve) => (transaction.oncomplete = resolve));
    open.result.close();
  });

const restore = (page: Page) =>
  page.evaluate(async () => {
    const open = indexedDB.open('app', 1);
    await new Promise((resolve) => (open.onsuccess = resolve));
    const request = open.result.transaction('handles').objectStore('handles').get('file');
    await new Promise((resolve) => (request.onsuccess = resolve));
    window.handle = request.result;
    open.result.close();
  });

const click = async (page: Page, run: () => Promise<string>): Promise<string> => {
  await page.evaluate((run) => {
    const button = document.querySelector('button')!;
    delete button.dataset.result;
    button.onclick = async () => {
      button.onclick = null;
      button.dataset.result = await eval(`(${run})()`).catch((error: Error) => error.name);
    };
  }, String(run));
  await page.locator('button').click();
  await expect(page.locator('button')).toHaveAttribute('data-result', /./);
  return (await page.locator('button').getAttribute('data-result'))!;
};

test('a page saves to a new file and reads it back', async ({ session, site }) => {
  const file = session.path('data.json');
  await session.answer({ pick: [file] });
  const types = [{ description: 'Data', accept: { 'application/json': ['.json'] } }];
  expect(await pick(site, 'save', { suggestedName: 'data.json', types })).toBe('ok');
  expect(await readFile(file, 'utf8')).toBe('');

  expect(await write(site, '{"a":"ä"}')).toBe('ok');
  expect(await readFile(file, 'utf8')).toBe('{"a":"ä"}');
  expect(await read(site)).toBe('{"a":"ä"}');
  const info = await site.evaluate(async () => {
    const { name, type, lastModified } = await window.handle.getFile();
    return { name, type, lastModified };
  });
  expect(info).toEqual({
    name: 'data.json',
    type: 'application/json',
    lastModified: Math.floor((await stat(file)).mtimeMs),
  });
  expect(await session.dialogs()).toHaveLength(1);
});

test('a stored handle works after a reload and after a restart, without a question', async ({ session, site }) => {
  const file = session.path('data.json');
  await session.answer({ pick: [file] });
  await pick(site, 'save');
  await store(site);

  await site.reload();
  await restore(site);
  expect(await write(site, 'after reload')).toBe('ok');

  await session.stop();
  await writeFile(file, 'changed outside');
  const page = await session.start();
  await restore(page);
  expect(await permission(page, 'readwrite')).toBe('granted');
  expect(await read(page)).toBe('changed outside');
  expect(await write(page, 'after restart')).toBe('ok');
  expect(await readFile(file, 'utf8')).toBe('after restart');
  expect(await session.dialogs()).toHaveLength(1);
});

test('an opened file is read-only until the user allows changes', async ({ session, site }) => {
  const file = session.path('notes.txt');
  await writeFile(file, 'before');
  await session.answer({ pick: [file], allow: false });
  expect(await pick(site, 'open')).toBe('ok');
  expect(await read(site)).toBe('before');
  expect(await permission(site, 'readwrite')).toBe('prompt');
  expect(await write(site, 'refused')).toBe('NotAllowedError');
  expect(await readFile(file, 'utf8')).toBe('before');

  await session.answer({ allow: true });
  expect(await click(site, () => window.handle.requestPermission({ mode: 'readwrite' }))).toBe('granted');
  expect(await write(site, 'after')).toBe('ok');
  expect(await readFile(file, 'utf8')).toBe('after');
});

test('closing the dialog is an AbortError, and no click is a SecurityError', async ({ session, site }) => {
  await session.answer({});
  expect(await pick(site, 'save')).toBe('AbortError');
  await site.reload();
  const error = await site.evaluate(async (wait) => {
    // Playwright runs this as if the user had clicked. Firefox forgets the click after a moment.
    await new Promise((resolve) => setTimeout(resolve, wait));
    return window.showSaveFilePicker().then(
      () => 'ok',
      (error: Error) => error.name,
    );
  }, CLICK_LASTS_MS * 2);
  expect(error).toBe('SecurityError');
  expect(await session.dialogs()).toHaveLength(1);
});

test('a deleted file is reported and stays deleted', async ({ session, site }) => {
  const file = session.path('gone.txt');
  await session.answer({ pick: [file] });
  await pick(site, 'save');
  await rm(file);
  expect(await read(site)).toBe('NotFoundError');
  expect(await write(site, 'back')).toBe('NotFoundError');
  expect(existsSync(file)).toBe(false);
});

test('a file of several megabytes arrives whole', async ({ session, site }) => {
  const file = session.path('large.txt');
  const text = 'Timer ⏱ '.repeat(900_000);
  await session.answer({ pick: [file] });
  await pick(site, 'save');
  expect(await write(site, text)).toBe('ok');
  expect((await readFile(file, 'utf8')) === text).toBe(true);
  expect((await read(site)) === text).toBe(true);
});

test('a stream, existing content and an abort follow the File System Access rules', async ({ session, site }) => {
  const file = session.path('stream.txt');
  await session.answer({ pick: [file] });
  await pick(site, 'save');
  await site.evaluate(async () => new Blob(['hello world']).stream().pipeTo(await window.handle.createWritable()));
  expect(await readFile(file, 'utf8')).toBe('hello world');

  const isWritable = await site.evaluate(async () => {
    const writable = await window.handle.createWritable({ keepExistingData: true });
    await writable.seek(6);
    await writable.write('W');
    await writable.truncate(8);
    await writable.close();
    return writable instanceof FileSystemWritableFileStream;
  });
  expect(isWritable).toBe(true);
  expect(await readFile(file, 'utf8')).toBe('hello Wo');

  await site.evaluate(async () => {
    const writable = await window.handle.createWritable();
    await writable.write('dropped');
    await writable.abort();
  });
  expect(await readFile(file, 'utf8')).toBe('hello Wo');
});

test('the same file gives the same entry, and a worker gets an error instead of an empty file', async ({
  session,
  site,
}) => {
  const file = session.path('same.txt');
  await session.answer({ pick: [file] });
  await pick(site, 'save');
  await write(site, 'content');
  await site.evaluate(() => Object.assign(window, { first: window.handle }));
  await pick(site, 'open');
  const same = await site.evaluate(() =>
    (window as unknown as { first: FileSystemHandle }).first.isSameEntry(window.handle),
  );
  expect(same).toBe(true);

  const inWorker = await site.evaluate(async () => {
    const code =
      'onmessage = ({ data }) => data.getFile().then((file) => postMessage(file.size), (e) => postMessage(e.name))';
    const worker = new Worker(URL.createObjectURL(new Blob([code])));
    worker.postMessage(window.handle);
    return new Promise((resolve) => (worker.onmessage = ({ data }) => resolve(data)));
  });
  expect(inWorker).toBe('NotFoundError');
});

test("the page's own private files keep working", async ({ site }) => {
  const text = await site.evaluate(async () => {
    const handle = await (await navigator.storage.getDirectory()).getFileHandle('own.txt', { create: true });
    const writable = await handle.createWritable();
    await writable.write('own');
    await writable.close();
    return `${await handle.queryPermission()} ${await (await handle.getFile()).text()}`;
  });
  expect(text).toBe('granted own');
});

test("another site or a sandboxed page can't use the id of a file", async ({ session, site }) => {
  const file = session.path('private.txt');
  await writeFile(file, 'private');
  await session.answer({ pick: [file] });
  await pick(site, 'open');
  const id = await site.evaluate(async () => {
    const folder = await (await navigator.storage.getDirectory()).getDirectoryHandle('.fs-access-polyfill');
    for await (const name of folder.keys()) return name;
    return undefined;
  });

  const readWithId = (page: Page) =>
    page.evaluate(
      ([event, id]) => {
        const { port1, port2 } = new MessageChannel();
        window.dispatchEvent(new MessageEvent(event!, { ports: [port2] }));
        port1.postMessage({ id: 1, op: 'read', args: { id } });
        return new Promise((resolve) => (port1.onmessage = ({ data }) => resolve(data.reply)));
      },
      [CONNECT_EVENT, id],
    );
  expect(await readWithId(site)).toHaveProperty('ok');
  const other = await session.open('https://other.test/');
  expect(await readWithId(other)).toEqual({ error: { name: 'NotFoundError', message: expect.any(String) } });
  const sandboxed = await session.open('https://app.test/sandboxed');
  expect(await readWithId(sandboxed)).toEqual({ error: { name: 'SecurityError', message: expect.any(String) } });
});

test('a page that skips the API can only open the dialog', async ({ session, site }) => {
  const secret = session.path('secret.txt');
  await writeFile(secret, 'secret');
  await session.answer({});
  for (const extra of [
    { op: 'read', path: secret },
    { op: 'write', path: secret, data: '', last: true },
  ]) {
    const request = { id: 1, op: 'pickOpen', args: { id: 1, types: [], multiple: false, ...extra } };
    await site.evaluate((setup) => (window.name = setup), JSON.stringify([CONNECT_EVENT, request]));
    const reply = await click(site, async () => {
      const [event, request] = JSON.parse(window.name);
      const { port1, port2 } = new MessageChannel();
      window.dispatchEvent(new MessageEvent(event, { ports: [port2] }));
      port1.postMessage(request);
      return new Promise<string>((resolve) => {
        port1.onmessage = ({ data }) => resolve(data.reply.error?.name ?? 'ok');
        setTimeout(resolve, 3_000, 'no reply');
      });
    });
    expect(reply).toBe('AbortError');
  }
  expect((await session.dialogs()).map(({ dialog }) => dialog)).toEqual(['open', 'open']);
  expect(await readFile(secret, 'utf8')).toBe('secret');
});
