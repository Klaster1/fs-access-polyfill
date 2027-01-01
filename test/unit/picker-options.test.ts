import assert from 'node:assert/strict';
import { test } from 'node:test';
import { parsePickerOptions } from '../../extension/src/picker-options.ts';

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
