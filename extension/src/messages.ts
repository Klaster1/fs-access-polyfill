export type Mode = 'read' | 'readwrite';

export type FileType = { description: string; extensions: string[] };

export type PickerOptions = {
  types: FileType[];
  excludeAcceptAllOption: boolean;
  multiple: boolean;
  suggestedName: string | undefined;
  /** A well-known folder, or a picked file whose folder the dialog opens in. */
  startIn: string | { id: string } | undefined;
};

/** What a page knows of a file: never its path. */
export type PickedFile = { id: string; name: string };

/** What a page can ask the background script for. */
export type PageApi = {
  pickOpen(options: PickerOptions): PickedFile[];
  pickSave(options: PickerOptions): PickedFile[];
  queryPermission(args: { id: string; mode: Mode }): PermissionState;
  requestPermission(args: { id: string; mode: Mode }): PermissionState;
  read(args: { id: string }): { bytes: ArrayBuffer; lastModified: number; type: string };
  write(args: { id: string; bytes: ArrayBuffer }): void;
};

export type PageOp = keyof PageApi;
export type Args<Op extends PageOp> = Parameters<PageApi[Op]>[0];
export type Result<Op extends PageOp> = ReturnType<PageApi[Op]>;

export type PageRequest = { op: PageOp; args: unknown };
export type Reply = { ok: unknown } | { error: { name: string; message: string } };

/** The bridge adds `userGesture`. The page can't be trusted to tell. */
export type BackgroundRequest = PageRequest & { userGesture: boolean };

/** The event that hands the page's end of a `MessageChannel` to the bridge. */
export const CONNECT_EVENT = 'fs-access-polyfill:connect';
/** The event that asks the page to connect, for when its script ran before the bridge. */
export const READY_EVENT = 'fs-access-polyfill:ready';
