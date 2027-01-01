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
  const types = Array.from(options.types ?? [], parseType).filter(({ extensions }) => extensions.length > 0);
  const excludeAcceptAllOption = Boolean(options.excludeAcceptAllOption);
  if (excludeAcceptAllOption && types.length === 0) throw new TypeError('Need at least one accepted type');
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
