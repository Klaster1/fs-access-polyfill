import type { CompanionStatus } from './companion.ts';
import { type LinkedFile, listFiles, saveFile } from './linked-files.ts';

const SETUP_REASON: Record<Exclude<CompanionStatus, 'ready'>, string> = {
  missing: 'Firefox needs a small companion program to reach files on your disk.',
  outdated: 'The companion program on this PC does not match this version of the extension.',
};

const DOWNLOADS = 'https://github.com/Klaster1/fs-access-polyfill/releases/latest/download';
const installCommand = (system: 'linux' | 'macos') =>
  `curl -L ${DOWNLOADS}/fs-access-polyfill-${system}.tar.gz | tar xz && ./fs-access-polyfill`;

const ACCESS = { read: 'Can open', readwrite: 'Can open and save' };

const element = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const clone = (id: string) => element<HTMLTemplateElement>(id).content.cloneNode(true) as DocumentFragment;

const fileRow = (id: string, file: LinkedFile & { access: keyof typeof ACCESS }) => {
  const row = clone('file-template');
  const name = row.querySelector<HTMLElement>('.name')!;
  name.textContent = file.name;
  name.title = file.path;
  row.querySelector('.access')!.textContent = ACCESS[file.access];
  const button = row.querySelector('button')!;
  button.ariaLabel = `Remove access to ${file.name}`;
  button.addEventListener('click', () => saveFile(id, { ...file, access: 'none' }));
  return row;
};

const showFiles = async () => {
  const files = (await listFiles()).flatMap(([id, { access, ...file }]) =>
    access === 'none' ? [] : [{ id, ...file, access }],
  );
  const sites = Object.entries(Object.groupBy(files, ({ origin }) => origin)).sort(([a], [b]) => a.localeCompare(b));
  element('empty').hidden = files.length > 0;
  element('sites').replaceChildren(
    ...sites.map(([origin, siteFiles]) => {
      const site = clone('site-template');
      site.querySelector('h2')!.textContent = origin;
      site.querySelector('ul')!.append(...siteFiles!.map(({ id, ...file }) => fileRow(id, file)));
      return site;
    }),
  );
};

const refresh = async (): Promise<CompanionStatus> => {
  const status: CompanionStatus = await browser.runtime.sendMessage('refreshStatus');
  element('setup').hidden = status === 'ready';
  element('files').hidden = status !== 'ready';
  if (status !== 'ready') element('setup-reason').textContent = SETUP_REASON[status];
  return status;
};

const showSetupSteps = async () => {
  const { os } = await browser.runtime.getPlatformInfo();
  if (os === 'win') return;
  element('setup-windows').hidden = true;
  element('setup-terminal').hidden = false;
  element('setup-terminal').querySelector('code')!.textContent = installCommand(os === 'mac' ? 'macos' : 'linux');
};

element('check').addEventListener('click', async () => {
  const status = await refresh();
  element('still-missing').textContent = status === 'ready' ? '' : 'The companion is not installed yet.';
});
browser.storage.local.onChanged.addListener(showFiles);

showSetupSteps();
showFiles();
refresh();
