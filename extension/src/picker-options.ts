import type { FileType, PickerOptions } from './messages.ts';

type AcceptType = { description?: string; accept?: Record<string, string | string[]> };

/** The options of `showOpenFilePicker` and `showSaveFilePicker`, as a page passes them. */
export type PagePickerOptions = {
  types?: AcceptType[];
  excludeAcceptAllOption?: boolean;
  multiple?: boolean;
  suggestedName?: string;
  startIn?: string | FileSystemHandle;
};

const FOLDERS = ['desktop', 'documents', 'downloads', 'music', 'pictures', 'videos'];
const EXTENSION = /^\.[A-Za-z0-9.+_-]{1,16}$/;
const MIME_TYPE = /^[^\s/;]+\/[^\s/;]+$/;

const MAX_TYPES = 100;
const MAX_TEXT = 500;

const parseType = ({ description, accept }: AcceptType): FileType => {
  const extensions = Object.entries(accept ?? {}).flatMap(([mimeType, value]) => {
    if (!MIME_TYPE.test(mimeType)) throw new TypeError(`Invalid type: ${mimeType}`);
    return value;
  });
  for (const extension of extensions) {
    if (!EXTENSION.test(extension)) throw new TypeError(`Extension '${extension}' is not valid.`);
  }
  return { description: String(description ?? ''), extensions };
};

/** Throws the `TypeError` that Chrome throws for invalid options. */
export const parsePickerOptions = (options: PagePickerOptions = {}): Omit<PickerOptions, 'startIn'> => {
  const parsed = Array.from(options.types ?? [], parseType);
  if (options.excludeAcceptAllOption && parsed.length === 0) throw new TypeError('Need at least one accepted type');
  // A type can have a MIME type only. The dialogs filter by extension, so such a type accepts every file.
  const types = parsed.filter(({ extensions }) => extensions.length > 0);
  const excludeAcceptAllOption = Boolean(options.excludeAcceptAllOption) && types.length === parsed.length;
  if (typeof options.startIn === 'string' && !FOLDERS.includes(options.startIn)) {
    throw new TypeError(
      `The provided value '${options.startIn}' is not a valid enum value of type WellKnownDirectory.`,
    );
  }
  return {
    types,
    excludeAcceptAllOption,
    multiple: Boolean(options.multiple),
    suggestedName: options.suggestedName === undefined ? undefined : String(options.suggestedName),
  };
};

/**
 * Builds the options again from a message. A page can send one without `parsePickerOptions`, with any fields in it.
 * Throws a `TypeError` for a message that `parsePickerOptions` can't have made.
 */
export const checkPickerOptions = (message: unknown): PickerOptions => {
  const { types, excludeAcceptAllOption, multiple, suggestedName, startIn } = message as PickerOptions;
  if (types.length > MAX_TYPES) throw new TypeError('Too many types');
  return {
    types: Array.from(types, ({ description, extensions }) => {
      if (extensions.length > MAX_TYPES || !Array.from(extensions).every((extension) => EXTENSION.test(extension))) {
        throw new TypeError('Invalid extensions');
      }
      return { description: String(description).slice(0, MAX_TEXT), extensions: Array.from(extensions, String) };
    }),
    excludeAcceptAllOption: Boolean(excludeAcceptAllOption),
    multiple: Boolean(multiple),
    suggestedName: suggestedName === undefined ? undefined : String(suggestedName).slice(0, MAX_TEXT),
    startIn: typeof startIn === 'object' ? { id: String(startIn.id) } : FOLDERS.find((folder) => folder === startIn),
  };
};
