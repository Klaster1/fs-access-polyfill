# fs-access-polyfill

A Firefox extension (TypeScript, `extension/`) and a native companion (Rust, `companion/`) that give web pages Chrome's file pickers. `docs/protocol.md` is the contract between them. Change it in the same commit as the code.

## How it works

- `page.ts` runs in the page and replaces the API. `bridge.ts` runs in the extension's world of the same page and passes requests on. `background.ts` checks the permission. `companion.ts` talks to the program.
- The page is not trusted. It can skip `page.ts` and send the bridge any message, so `background.ts` checks every field again. It holds an id, never a path. `background.ts` takes the origin from the sender, and `bridge.ts` checks the user's click.
- A page gets a real handle from its private file system, so Firefox can store it in IndexedDB. `placeholders.ts` explains the trick.
- Firefox can stop the background script while no companion is connected. Keep nothing in its variables that must last.
- The content scripts are registered only while the companion answers, so sites see plain Firefox without it.

## Rules

- The extension id in `extension/manifest.json` is registered on addons.mozilla.org. Never change it: installed copies would lose their updates and their files.
- A new field or `op` that an old companion can't handle needs a new `protocol` number on both sides.
- The companion's error messages reach the page. Never put a path in one.
- `scripted-dialogs` is a cargo feature for the browser tests. Never turn it on in a release.

## Checks

- `npm run typecheck`, `npm run format:check`, `npm test`, `npm run lint` after `npm run build`.
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` in `companion/`.
- `npm run build:test && npm run test:e2e` runs the extension with the companion in Playwright's Firefox. The tests register a companion of their own and leave an installed one alone.

## Commits and releases

The version, `CHANGELOG.md` and the releases come from the commit titles, through [release-please](https://github.com/googleapis/release-please). Never edit the version in `package.json` or `CHANGELOG.md` by hand. The extension and the companion take their version from `package.json`.

- Write every commit title and pull request title as a [Conventional Commit](https://www.conventionalcommits.org).
- `feat`, `fix`, `perf` and `revert` go into the changelog and make a release. Write their subject for users: one visible change, no internals.
- A release signs the extension with the `WEB_EXT_API_KEY` and `WEB_EXT_API_SECRET` repository secrets.
