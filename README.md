<div align="center"><img src="extension/static/icon.svg" width="64" height="64" alt=""></div>

# fs-access-polyfill

A Firefox extension that adds `showOpenFilePicker` and `showSaveFilePicker` from the [File System Access API](https://developer.mozilla.org/en-US/docs/Web/API/File_System_API). Web apps that save to a file on your disk in Chrome can do the same in Firefox, with no changes on their side.

I made it for [Timer](https://github.com/Klaster1/timer-5), which syncs its tasks to a file. Mozilla [decided against](https://github.com/mozilla/standards-positions/issues/154) this part of the API, so a page can't do it there on its own.

## Install

You need two parts: the extension, and a small companion program that reads and writes the files. An extension can't touch the disk by itself.

1. Install the companion.
   - Windows: download [fs-access-polyfill.exe](https://github.com/Klaster1/fs-access-polyfill/releases/latest/download/fs-access-polyfill.exe) and open it once. It shows a message only if something goes wrong. The program isn't signed, so Windows may warn you about it.
   - macOS:
     ```sh
     curl -L https://github.com/Klaster1/fs-access-polyfill/releases/latest/download/fs-access-polyfill-macos.tar.gz | tar xz && ./fs-access-polyfill
     ```
   - Linux (x86-64, Ubuntu 22.04, Debian 12 or newer):
     ```sh
     curl -L https://github.com/Klaster1/fs-access-polyfill/releases/latest/download/fs-access-polyfill-linux.tar.gz | tar xz && ./fs-access-polyfill
     ```
2. Open [fs-access-polyfill.xpi](https://github.com/Klaster1/fs-access-polyfill/releases/latest/download/fs-access-polyfill.xpi) in Firefox 142 or newer.
3. Reload the pages that need it.

The companion copies itself to your user folder and registers with Firefox. It is not a service: Firefox starts it when the extension needs it, and it exits with Firefox.

To remove the companion, use "Installed apps" on Windows, or run this:

```sh
~/.local/share/fs-access-polyfill/fs-access-polyfill --uninstall                         # Linux
~/Library/Application\ Support/FS\ Access\ Polyfill/fs-access-polyfill --uninstall       # macOS
```

On Linux, the file dialogs come from the desktop portal, and the question about changes needs Zenity or KDialog. Most desktops have both parts.

### Firefox from Flatpak

Its sandbox keeps the companion out by default. Firefox 157 and newer can reach it through a system helper, which takes three more steps:

1. Install `xdg-native-messaging-proxy`. Fedora 44, Ubuntu 26.04 and Debian 13 backports have the package.
2. Let Firefox talk to it:
   ```sh
   flatpak override --user --talk-name=org.freedesktop.NativeMessagingProxy org.mozilla.firefox
   ```
3. In `about:config`, set `widget.use-xdg-desktop-portal.native-messaging-proxy` to `2`. Then restart Firefox.

This lets any extension with the "Exchange messages with programs other than Firefox" permission start its registered program, as in Firefox outside Flatpak.

## What a site can do

- A site gets a file only when you pick it in the system's file dialog. It sees the file's name and content, not its path.
- A file you save is writable from then on. A file you open is read-only until you allow changes.
- The access stays after a restart. Chrome asks again, this extension doesn't. The toolbar button lists the files of each site and removes the access.
- System folders and folders with passwords, keys or application data, such as `.ssh`, are off limits.

## What is missing

- `showDirectoryPicker` and dropped files.
- Picked files inside web workers. A worker gets a `NotFoundError`.
- Files over 512 MB, since a file goes through memory as a whole.
- Pages inside frames.
- Private windows and Firefox for Android.
- Firefox from Snap. I haven't tried it.

## Development

You need Node.js 26.15, Rust and, on Windows, the Visual Studio build tools.

```sh
npm ci
npm run build             # the extension, in dist/extension
npm run build:companion   # the companion, in companion/target/release
npm test                  # unit tests
npx playwright install firefox
npm run build:test && npm run test:e2e
cargo test --manifest-path companion/Cargo.toml
```

To try your own build, run the built companion once. Then load `dist/extension/manifest.json` in `about:debugging`.

[docs/protocol.md](docs/protocol.md) describes the messages between the two parts.

## License

[MIT](LICENSE)
