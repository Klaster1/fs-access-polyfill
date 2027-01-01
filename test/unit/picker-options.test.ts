import assert from 'node:assert/strict';
import { test } from 'node:test';
import { checkPickerOptions, parsePickerOptions } from '../../extension/src/picker-options.ts';

test('no options mean every file type and one file', () => {
  assert.deepEqual(parsePickerOptions(), {
    types: [],
    excludeAcceptAllOption: false,
    multiple: false,
    suggestedName: undefined,
  });
});

test('the extensions of all MIME types of an entry come together', () => {
  const { types } = parsePickerOptions({
    types: [{ description: 'Images', accept: { 'image/png': '.png', 'image/jpeg': ['.jpg', '.jpeg'] } }],
  });
  assert.deepEqual(types, [{ description: 'Images', extensions: ['.png', '.jpg', '.jpeg'] }]);
});

test('invalid options throw a TypeError', () => {
  const invalid = [
    { types: [{ accept: { 'text/plain': 'txt' } }] },
    { types: [{ accept: { 'text/plain': ['.t;*.*'] } }] },
    { types: [{ accept: { text: ['.txt'] } }] },
    { excludeAcceptAllOption: true },
    { startIn: 'C:\\Windows' },
  ];
  for (const options of invalid) assert.throws(() => parsePickerOptions(options), TypeError);
});

test('a type without extensions accepts every file', () => {
  const options = { types: [{ accept: { 'image/*': [] } }], excludeAcceptAllOption: true };
  const { types, excludeAcceptAllOption } = parsePickerOptions(options);
  assert.deepEqual({ types, excludeAcceptAllOption }, { types: [], excludeAcceptAllOption: false });
});

test('a message keeps the known options and nothing else', () => {
  const parsed = { ...parsePickerOptions({ types: [{ accept: { 'text/plain': '.txt' } }] }), startIn: { id: 'a' } };
  assert.deepEqual(checkPickerOptions({ ...parsed, op: 'read', id: 1, path: '/etc/passwd' }), parsed);
  assert.equal(checkPickerOptions({ types: [], startIn: '/etc' }).startIn, undefined);
  assert.deepEqual(checkPickerOptions({ types: [], startIn: { path: '/etc', id: 'a' } }).startIn, { id: 'a' });
  for (const types of [undefined, [{ description: '', extensions: ['*'] }], Array(101).fill({ extensions: [] })]) {
    assert.throws(() => checkPickerOptions({ types }), TypeError);
  }
});
