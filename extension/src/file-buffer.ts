const invalid = (message: string) => new TypeError(message);

const toBytes = async (data: unknown): Promise<Uint8Array> => {
  if (data instanceof Blob) return new Uint8Array(await data.arrayBuffer());
  if (data instanceof ArrayBuffer) return new Uint8Array(data);
  if (ArrayBuffer.isView(data)) return new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
  return new TextEncoder().encode(String(data));
};

const isParams = (chunk: unknown): chunk is WriteParams =>
  typeof chunk === 'object' &&
  chunk !== null &&
  !(chunk instanceof Blob || chunk instanceof ArrayBuffer || ArrayBuffer.isView(chunk));

const checkOffset = (value: number | null | undefined, name: string): number => {
  if (value === undefined || value === null || !(value >= 0))
    throw invalid(`Invalid params passed. ${name} is required`);
  return Math.trunc(value);
};

/** Holds what a page writes until it closes the file, with the cursor rules of `FileSystemWritableFileStream`. */
export class FileBuffer {
  private buffer: Uint8Array<ArrayBuffer>;
  private size: number;
  private cursor = 0;

  constructor(content: ArrayBuffer = new ArrayBuffer(0)) {
    this.buffer = new Uint8Array(content);
    this.size = content.byteLength;
  }

  async apply(chunk: FileSystemWriteChunkType): Promise<void> {
    if (!isParams(chunk)) return this.write(await toBytes(chunk));
    switch (chunk.type) {
      case 'write':
        if (chunk.data === undefined || chunk.data === null)
          throw invalid('Invalid params passed. write requires data');
        if (chunk.position !== undefined && chunk.position !== null) {
          this.cursor = checkOffset(chunk.position, 'position');
        }
        return this.write(await toBytes(chunk.data));
      case 'seek':
        this.cursor = checkOffset(chunk.position, 'position');
        return;
      case 'truncate':
        this.resize(checkOffset(chunk.size, 'size'));
        this.cursor = Math.min(this.cursor, this.size);
        return;
      default:
        throw invalid('Invalid params passed. Unknown type');
    }
  }

  content(): ArrayBuffer {
    return this.buffer.buffer.slice(0, this.size);
  }

  private write(bytes: Uint8Array): void {
    const end = this.cursor + bytes.byteLength;
    if (end > this.size) this.resize(end);
    this.buffer.set(bytes, this.cursor);
    this.cursor = end;
  }

  private resize(size: number): void {
    if (size > this.buffer.byteLength) {
      // Doubling keeps many small writes from copying the whole file each time.
      const grown = new Uint8Array(Math.max(size, this.buffer.byteLength * 2));
      grown.set(this.buffer.subarray(0, this.size));
      this.buffer = grown;
    } else {
      this.buffer.fill(0, Math.min(size, this.size), this.size);
    }
    this.size = size;
  }
}
