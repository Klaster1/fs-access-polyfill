import type { DiskFile } from './companion.ts';
import type { Mode } from './messages.ts';

/** A file that the user picked for a site. The site holds only its id. */
export type LinkedFile = DiskFile & {
  origin: string;
  /** `none` after the user removed the access. The record stays, so that the site can ask again. */
  access: Mode | 'none';
};

const PREFIX = 'file:';

export const allows = (access: LinkedFile['access'], mode: Mode) => access === 'readwrite' || access === mode;

export const listFiles = async (): Promise<[id: string, file: LinkedFile][]> =>
  Object.entries(await browser.storage.local.get())
    .filter(([key]) => key.startsWith(PREFIX))
    .map(([key, file]) => [key.slice(PREFIX.length), file]);

export const findFile = async (id: string): Promise<LinkedFile | undefined> =>
  (await browser.storage.local.get(PREFIX + id))[PREFIX + id];

export const saveFile = (id: string, file: LinkedFile): Promise<void> =>
  browser.storage.local.set({ [PREFIX + id]: file });

/** A file that the site already has keeps its id, so that `isSameEntry` is true for its handles. */
export const linkFile = async (origin: string, { path, name }: DiskFile, mode: Mode): Promise<string> => {
  const known = (await listFiles()).find(([, file]) => file.origin === origin && file.path === path);
  const id = known?.[0] ?? crypto.randomUUID();
  const access = known && allows(known[1].access, mode) ? known[1].access : mode;
  await saveFile(id, { origin, path, name, access });
  return id;
};
