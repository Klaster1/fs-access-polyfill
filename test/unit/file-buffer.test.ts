import assert from 'node:assert/strict';
import { test } from 'node:test';
import { FileBuffer } from '../../extension/src/file-buffer.ts';

const encode = (text: string) => new TextEncoder().encode(text).buffer;
const textOf = (buffer: FileBuffer) => new TextDecoder().decode(buffer.content());

test('writes follow each other, whatever their type', async () => {
  const buffer = new FileBuffer();
  await buffer.apply('a€');
  await buffer.apply(new Blob(['b']));
  await buffer.apply(encode('c'));
  await buffer.apply(new Uint8Array(encode('xdx'), 1, 1));
  await buffer.apply({ type: 'write', data: 'e' });
  assert.equal(textOf(buffer), 'a€bcde');
});

test('seek and position move the cursor', async () => {
  const buffer = new FileBuffer(encode('hello world'));
  await buffer.apply({ type: 'seek', position: 6 });
  await buffer.apply('W');
  await buffer.apply({ type: 'write', position: 0, data: 'H' });
  await buffer.apply('E');
  assert.equal(textOf(buffer), 'HEllo World');
});

test('a write past the end fills the gap with zeros', async () => {
  const buffer = new FileBuffer(encode('ab'));
  await buffer.apply({ type: 'write', position: 4, data: 'c' });
  assert.equal(textOf(buffer), 'ab\0\0c');
});

test('truncate cuts, extends with zeros and pulls the cursor back', async () => {
  const buffer = new FileBuffer(encode('abcdef'));
  await buffer.apply({ type: 'seek', position: 6 });
  await buffer.apply({ type: 'truncate', size: 2 });
  await buffer.apply('X');
  assert.equal(textOf(buffer), 'abX');
  await buffer.apply({ type: 'truncate', size: 5 });
  assert.equal(textOf(buffer), 'abX\0\0');
});

test('invalid commands throw a TypeError', async () => {
  const buffer = new FileBuffer();
  const invalid = [
    { type: 'write' },
    { type: 'seek' },
    { type: 'truncate' },
    { type: 'seek', position: -1 },
    { type: 'other' },
  ];
  for (const chunk of invalid) await assert.rejects(buffer.apply(chunk as WriteParams), TypeError);
});
