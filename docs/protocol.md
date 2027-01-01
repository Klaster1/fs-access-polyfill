# Companion protocol

The extension starts the companion through [native messaging](https://developer.mozilla.org/en-US/docs/Mozilla/Add-ons/WebExtensions/Native_messaging) under the host name `fs_access_polyfill`. Every message is UTF-8 JSON with a 32-bit length in native byte order in front of it. Firefox drops a message from the companion that is larger than 1 MB.

The extension sends requests. Each one has an `id`, unique within the connection, and an `op`. The companion ends each request with one message that has either `result` or `error`. Requests can finish out of order: a file dialog stays open while other files are read and written.

```jsonc
{ "id": 7, "op": "read", "path": "C:\\Users\\me\\data.json" }
{ "id": 7, "data": "…base64…" }                                  // zero or more, in order
{ "id": 7, "result": { "lastModified": 1767268800000, "type": "application/json" } }
{ "id": 8, "error": { "name": "NotFoundError", "message": "…" } }
```

`error.name` is the name of the `DOMException` that the page gets. `error.message` never holds a path, because the page can read it.

| `op`       | Fields                                                          | `result`                      |
| ---------- | --------------------------------------------------------------- | ----------------------------- |
| `hello`    |                                                                 | `{ version, protocol }`       |
| `pickOpen` | `types`, `excludeAcceptAllOption`, `multiple`, `startIn?`       | `{ files: [{ path, name }] }` |
| `pickSave` | `types`, `excludeAcceptAllOption`, `suggestedName?`, `startIn?` | `{ files: [{ path, name }] }` |
| `confirm`  | `origin`, `name`, `mode`                                        | `{ allowed }`                 |
| `read`     | `path`                                                          | `{ lastModified, type }`      |
| `write`    | `path`, `origin`, `data`, `last`                                | `{}`                          |

- **`hello`**: `protocol` is `1`. The extension refuses a companion with another number.
- **`types`**: `[{ description, extensions: [".json"] }]`.
- **`startIn`**: a well-known folder (`desktop`, `documents`, `downloads`, `music`, `pictures`, `videos`) or `{ "path": … }`, whose folder the dialog opens in.
- **`pickOpen`, `pickSave`**: the `AbortError` means that the user closed the dialog. `pickSave` leaves an empty file, as Chrome does.
- **`confirm`**: asks the user whether `origin` may use the file. `mode` is `read` or `readwrite`.
- **`read`**: `lastModified` is in epoch milliseconds. `type` is the MIME type that belongs to the file's extension, or an empty string.
- **`write`**: one request can span several messages with the same `id`. The companion collects `data` in a temporary file next to the target and replaces the target after the message with `"last": true`. A reader never sees half a file. A missing target is a `NotFoundError`: a page can't bring back a file that the user deleted. The file is then marked as a download: on Windows with the [mark of the web](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-fscc/6e3f7352-d11c-4d76-8c39-2516a9df36e8), which holds `origin`, and on macOS with the quarantine attribute. Linux has no such mark.

The companion refuses files in system folders and in folders that hold credentials or application data, for every `op` that has a path.
