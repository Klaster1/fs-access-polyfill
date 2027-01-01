import { FileBuffer } from './file-buffer.ts';
import { type Args, CONNECT_EVENT, type Mode, type PageOp, READY_EVENT, type Reply, type Result } from './messages.ts';
import { type PagePickerOptions, parsePickerOptions } from './picker-options.ts';
import { createHandle, idOf } from './placeholders.ts';

const { port1: port, port2: bridgePort } = new MessageChannel();
const waiting = new Map<number, (reply: Reply) => void>();
let lastRequest = 0;

port.onmessage = ({ data }: MessageEvent<{ id: number; reply: Reply }>) => {
  waiting.get(data.id)?.(data.reply);
  waiting.delete(data.id);
};

const connect = () => window.dispatchEvent(new MessageEvent(CONNECT_EVENT, { ports: [bridgePort] }));
window.addEventListener(READY_EVENT, connect, { once: true });
connect();

const call = async <Op extends PageOp>(op: Op, args: Args<Op>): Promise<Result<Op>> => {
  const id = ++lastRequest;
  const reply = await new Promise<Reply>((resolve) => {
    waiting.set(id, resolve);
    port.postMessage({ id, op, args });
  });
  if ('error' in reply) throw new DOMException(reply.error.message, reply.error.name);
  return reply.ok as Result<Op>;
};

const pick = async (op: 'pickOpen' | 'pickSave', options?: PagePickerOptions): Promise<FileSystemFileHandle[]> => {
  const parsed = parsePickerOptions(options);
  const startIn = options?.startIn;
  const startId = startIn instanceof FileSystemHandle ? await idOf(startIn) : undefined;
  const files = await call(op, {
    ...parsed,
    startIn: typeof startIn === 'string' ? startIn : startId === undefined ? undefined : { id: startId },
  });
  return Promise.all(files.map(createHandle));
};

const readFile = async (id: string, name: string): Promise<File> => {
  const { bytes, lastModified, type } = await call('read', { id });
  return new File([bytes], name, { lastModified, type });
};

const openWritable = async (id: string, name: string, keepExistingData: boolean) => {
  const state = await call('requestPermission', { id, mode: 'readwrite' }).catch(() => 'denied');
  if (state !== 'granted') {
    throw new DOMException('The request is not allowed by the user agent or the platform.', 'NotAllowedError');
  }
  const buffer = new FileBuffer(keepExistingData ? await (await readFile(id, name)).arrayBuffer() : undefined);
  const stream = new WritableStream<FileSystemWriteChunkType>({
    write: (chunk) => buffer.apply(chunk),
    close: () => call('write', { id, bytes: buffer.content() }),
  });
  const write = async (chunk: FileSystemWriteChunkType) => {
    const writer = stream.getWriter();
    try {
      await writer.write(chunk);
    } finally {
      writer.releaseLock();
    }
  };
  Object.setPrototypeOf(stream, FileSystemWritableFileStream.prototype);
  return Object.assign(stream as FileSystemWritableFileStream, {
    write,
    seek: (position: number) => write({ type: 'seek', position }),
    truncate: (size: number) => write({ type: 'truncate', size }),
  });
};

const define = (target: object, members: Record<string, unknown>) => {
  for (const [name, value] of Object.entries(members)) {
    Object.defineProperty(target, name, { value, configurable: true, enumerable: true, writable: true });
  }
};

const native = {
  getFile: FileSystemFileHandle.prototype.getFile,
  createWritable: FileSystemFileHandle.prototype.createWritable,
  move: (FileSystemFileHandle.prototype as { move?: (...args: unknown[]) => Promise<void> }).move,
};

define(window, {
  showOpenFilePicker: async (options?: PagePickerOptions) => pick('pickOpen', options),
  showSaveFilePicker: async (options?: PagePickerOptions) => (await pick('pickSave', options))[0],
});

define(FileSystemHandle.prototype, {
  async queryPermission(this: FileSystemHandle, { mode = 'read' }: { mode?: Mode } = {}) {
    const id = await idOf(this);
    return id === undefined ? 'granted' : call('queryPermission', { id, mode });
  },
  async requestPermission(this: FileSystemHandle, { mode = 'read' }: { mode?: Mode } = {}) {
    const id = await idOf(this);
    return id === undefined ? 'granted' : call('requestPermission', { id, mode });
  },
});

define(FileSystemFileHandle.prototype, {
  async getFile(this: FileSystemFileHandle) {
    const id = await idOf(this);
    return id === undefined ? native.getFile.call(this) : readFile(id, this.name);
  },
  async createWritable(this: FileSystemFileHandle, options?: FileSystemCreateWritableOptions) {
    const id = await idOf(this);
    return id === undefined
      ? native.createWritable.call(this, options)
      : openWritable(id, this.name, Boolean(options?.keepExistingData));
  },
});

const { move } = native;
if (move) {
  define(FileSystemFileHandle.prototype, {
    async move(this: FileSystemFileHandle, ...args: unknown[]) {
      if ((await idOf(this)) === undefined) return move.apply(this, args);
      throw new DOMException('FS Access Polyfill cannot move files.', 'NotSupportedError');
    },
  });
}
