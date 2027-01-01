/**
 * A page gets a real `FileSystemFileHandle`, so Firefox itself can store it in IndexedDB and clone it. The handle
 * points at `.fs-access-polyfill/<id>/<name>` in the page's private file system, and the folder name ties it to the
 * picked file.
 *
 * No file exists there. Code that the extension doesn't reach, such as a worker, gets a `NotFoundError` in place of an
 * empty file that looks like the user's data.
 */
const FOLDER = '.fs-access-polyfill';

const ids = new WeakMap<FileSystemHandle, string | undefined>();

const makeHandle = async (folder: FileSystemDirectoryHandle, name: string): Promise<FileSystemFileHandle> => {
  const handle = await folder.getFileHandle(name, { create: true });
  // Another tab can remove the same file first.
  await folder.removeEntry(name).catch(() => undefined);
  return handle;
};

const findId = async (handle: FileSystemHandle): Promise<string | undefined> => {
  if (handle.kind !== 'file') return undefined;
  const root = await navigator.storage.getDirectory();
  const folder = await root.getDirectoryHandle(FOLDER).catch(() => undefined);
  if (!folder) return undefined;
  for await (const [id, entry] of folder.entries()) {
    const candidate = await makeHandle(entry as FileSystemDirectoryHandle, handle.name);
    if (await candidate.isSameEntry(handle)) return id;
  }
  return undefined;
};

export const createHandle = async ({ id, name }: { id: string; name: string }): Promise<FileSystemFileHandle> => {
  const root = await navigator.storage.getDirectory();
  const folder = await root.getDirectoryHandle(FOLDER, { create: true });
  const handle = await makeHandle(await folder.getDirectoryHandle(id, { create: true }), name);
  ids.set(handle, id);
  return handle;
};

/** Undefined for a handle from the page's own private file system. */
export const idOf = async (handle: FileSystemHandle): Promise<string | undefined> => {
  if (!ids.has(handle)) ids.set(handle, await findId(handle));
  return ids.get(handle);
};
