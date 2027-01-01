import {
  checkCompanion,
  type CompanionStatus,
  confirmAccess,
  PageError,
  pickFiles,
  readDiskFile,
  writeDiskFile,
} from './companion.ts';
import { allows, findFile, type LinkedFile, linkFile, saveFile } from './linked-files.ts';
import type { Args, BackgroundRequest, Mode, PageOp, PickedFile, PickerOptions, Reply, Result } from './messages.ts';
import { checkPickerOptions } from './picker-options.ts';

type Sender = { origin: string; userGesture: boolean };

declare global {
  namespace browser.runtime {
    interface MessageSender {
      origin?: string; // The type package lacks it.
    }
  }
}

const requireFile = async (id: string, origin: string): Promise<LinkedFile> => {
  const file = await findFile(id);
  if (file?.origin !== origin) throw new PageError('NotFoundError', 'The file is not linked to this site any more.');
  return file;
};

const requireMode = (mode: Mode) => {
  if (mode !== 'read' && mode !== 'readwrite') throw new TypeError(`Invalid mode: ${mode}`);
};

const requireAccess = async (id: string, origin: string, mode: Mode): Promise<LinkedFile> => {
  const file = await requireFile(id, origin);
  if (!allows(file.access, mode)) throw new PageError('NotAllowedError', 'The user has not allowed this.');
  return file;
};

let isPickerOpen = false;

const pick = async (
  op: 'pickOpen' | 'pickSave',
  message: PickerOptions,
  { origin, userGesture }: Sender,
): Promise<PickedFile[]> => {
  const { startIn, ...options } = checkPickerOptions(message);
  if (!userGesture) {
    throw new PageError('SecurityError', 'Must be handling a user gesture to show a file picker.');
  }
  if (isPickerOpen) throw new PageError('NotAllowedError', 'File picker already active.');
  isPickerOpen = true;
  try {
    const files = await pickFiles(op, {
      ...options,
      startIn: typeof startIn === 'object' ? { path: (await requireFile(startIn.id, origin)).path } : startIn,
    });
    const picked: PickedFile[] = [];
    for (const file of files) {
      picked.push({ id: await linkFile(origin, file, op === 'pickSave' ? 'readwrite' : 'read'), name: file.name });
    }
    return picked;
  } finally {
    isPickerOpen = false;
  }
};

const pageApi: { [Op in PageOp]: (args: Args<Op>, sender: Sender) => Promise<Result<Op>> } = {
  pickOpen: (options, sender) => pick('pickOpen', options, sender),
  pickSave: (options, sender) => pick('pickSave', options, sender),

  async queryPermission({ id, mode }, { origin }) {
    requireMode(mode);
    return allows((await requireFile(id, origin)).access, mode) ? 'granted' : 'prompt';
  },

  async requestPermission({ id, mode }, { origin, userGesture }) {
    requireMode(mode);
    const file = await requireFile(id, origin);
    if (allows(file.access, mode)) return 'granted';
    if (!userGesture) throw new PageError('SecurityError', 'User activation is required to request permissions.');
    if (!(await confirmAccess({ origin, name: file.name, mode }))) return 'denied';
    await saveFile(id, { ...file, access: mode });
    return 'granted';
  },

  async read({ id }, { origin }) {
    return readDiskFile((await requireAccess(id, origin, 'read')).path);
  },

  async write({ id, bytes }, { origin }) {
    if (!(bytes instanceof ArrayBuffer)) throw new TypeError('Invalid content');
    await writeDiskFile((await requireAccess(id, origin, 'readwrite')).path, origin, bytes);
  },
};

const CONTENT_SCRIPTS = [
  { id: 'bridge', js: ['bridge.js'] },
  { id: 'page', js: ['page.js'], world: 'MAIN' as const },
].map((script) => ({
  ...script,
  matches: browser.runtime.getManifest().host_permissions!,
  runAt: 'document_start' as const,
  persistAcrossSessions: true,
}));

/** Pages see the pickers only while the companion can serve them. Without it, their own fallbacks keep working. */
const updateContentScripts = async (status: CompanionStatus) => {
  const registered = await browser.scripting.getRegisteredContentScripts();
  if (status === 'ready' && registered.length === 0) await browser.scripting.registerContentScripts(CONTENT_SCRIPTS);
  if (status !== 'ready' && registered.length > 0) await browser.scripting.unregisterContentScripts();
};

const refreshStatus = async (): Promise<CompanionStatus> => {
  const status = await checkCompanion();
  await updateContentScripts(status);
  await browser.action.setBadgeText({ text: status === 'ready' ? '' : '!' });
  return status;
};

const replyTo = async (run: () => Promise<unknown>): Promise<Reply> => {
  try {
    return { ok: await run() };
  } catch (error) {
    if (error instanceof PageError) return { error: { name: error.name, message: error.message } };
    console.error(error);
    return { error: { name: 'UnknownError', message: 'FS Access Polyfill failed.' } };
  }
};

browser.runtime.onMessage.addListener((message: BackgroundRequest | 'refreshStatus', sender) => {
  if (message === 'refreshStatus') return refreshStatus();
  const { op, args, userGesture } = message;
  return replyTo(async () => {
    const { origin } = sender;
    // A sandboxed page has the origin "null", which all of them share.
    if (!origin || origin === 'null') throw new PageError('SecurityError', 'This page has no origin of its own.');
    if (!Object.hasOwn(pageApi, op)) throw new TypeError(`Invalid request: ${op}`);
    return pageApi[op](args as never, { origin, userGesture });
  });
});

browser.runtime.onStartup.addListener(refreshStatus);
browser.runtime.onInstalled.addListener(async ({ reason }) => {
  const status = await refreshStatus();
  if (reason === 'install' && status !== 'ready') await browser.tabs.create({ url: 'popup.html' });
});
