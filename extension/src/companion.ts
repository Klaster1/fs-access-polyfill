declare const HOST: string; // The build sets it. The tests talk to a companion of their own.
const PROTOCOL = 1;
// Below the companion's message limit with base64 and JSON around it.
const WRITE_CHUNK_BYTES = 8 * 1024 * 1024;

type Failure = { name: string; message: string };
type Message = { id: number; data?: string; result?: unknown; error?: Failure };
type Pending = {
  chunks: Uint8Array<ArrayBuffer>[];
  resolve: (result: unknown) => void;
  reject: (error: Error) => void;
};

export type CompanionStatus = 'ready' | 'missing' | 'outdated';

/** An error with the name of the `DOMException` that the page gets. */
export class PageError extends Error {
  constructor(name: string, message: string) {
    super(message);
    this.name = name;
  }
}

let port: browser.runtime.Port | undefined;
let lastId = 0;
const pending = new Map<number, Pending>();

const onMessage = (message: object) => {
  const { id, data, result, error } = message as Message;
  const request = pending.get(id);
  if (!request) return;
  if (data !== undefined) {
    request.chunks.push(Uint8Array.fromBase64(data));
    return;
  }
  pending.delete(id);
  if (error) request.reject(new PageError(error.name, error.message));
  else request.resolve(result);
};

const disconnect = () => {
  port?.disconnect();
  port = undefined;
  const requests = [...pending.values()];
  pending.clear();
  for (const { reject } of requests) {
    reject(new PageError('InvalidStateError', 'The FS Access Polyfill companion is not running.'));
  }
};

const connect = (): browser.runtime.Port => {
  if (port) return port;
  port = browser.runtime.connectNative(HOST);
  port.onMessage.addListener(onMessage);
  port.onDisconnect.addListener(disconnect);
  return port;
};

const open = <T>(): { id: number; chunks: Uint8Array<ArrayBuffer>[]; result: Promise<T> } => {
  const id = ++lastId;
  const chunks: Uint8Array<ArrayBuffer>[] = [];
  const result = new Promise<T>((resolve, reject) => {
    pending.set(id, { chunks, resolve: resolve as (result: unknown) => void, reject });
  });
  return { id, chunks, result };
};

const request = <T>(op: string, fields: object = {}): Promise<T> => {
  const { id, result } = open<T>();
  connect().postMessage({ ...fields, id, op });
  return result;
};

export type DiskFile = { path: string; name: string };
type DialogOptions = {
  types: { description: string; extensions: string[] }[];
  excludeAcceptAllOption: boolean;
  multiple: boolean;
  suggestedName: string | undefined;
  startIn: string | { path: string } | undefined;
};

export const pickFiles = async (op: 'pickOpen' | 'pickSave', options: DialogOptions): Promise<DiskFile[]> =>
  (await request<{ files: DiskFile[] }>(op, options)).files;

export const confirmAccess = async (fields: { origin: string; name: string; mode: string }): Promise<boolean> =>
  (await request<{ allowed: boolean }>('confirm', fields)).allowed;

export const readDiskFile = async (path: string) => {
  const { id, chunks, result } = open<{ lastModified: number; type: string }>();
  connect().postMessage({ id, op: 'read', path });
  const { lastModified, type } = await result;
  return { bytes: await new Blob(chunks).arrayBuffer(), lastModified, type };
};

export const writeDiskFile = async (path: string, origin: string, content: ArrayBuffer): Promise<void> => {
  const { id, result } = open<object>();
  const companion = connect();
  let start = 0;
  do {
    const bytes = new Uint8Array(content, start, Math.min(WRITE_CHUNK_BYTES, content.byteLength - start));
    start += bytes.byteLength;
    companion.postMessage({
      id,
      op: 'write',
      path,
      origin,
      data: bytes.toBase64(),
      last: start === content.byteLength,
    });
  } while (start < content.byteLength);
  await result;
};

export const checkCompanion = async (): Promise<CompanionStatus> => {
  try {
    const { protocol } = await request<{ protocol: number }>('hello');
    if (protocol === PROTOCOL) return 'ready';
    disconnect(); // The next check must start the program again, because the user may have updated it.
    return 'outdated';
  } catch {
    return 'missing';
  }
};
