# Platform

What Datardo asks of Tauri, of the system's web view and of the three operating systems under them. Features never
call the platform: they go through the runner and the bridge, and the code that touches the system is in `core/app`
(Tauri and its plugins), `core/storage` and `core/engines/src/transport`.

## Minimum versions

| What | Version | Where it is said |
| --- | --- | --- |
| Windows | 10, 64-bit (x64 and ARM64), with WebView2 | `core/app/tauri.conf.json` (the installers) |
| macOS | 12, Intel and Apple silicon | `core/app/tauri.conf.json` |
| Linux | a 64-bit desktop with glibc 2.31 or later and WebKitGTK; AppImage and `.deb` | `core/app/tauri.conf.json` |
| Tauri | 2 | `Cargo.toml` of the workspace ([D79](decisions.md#d79--the-crates-of-the-core)) |
| Rust, to build | the `rust-version` of the workspace | `Cargo.toml` |
| Node.js, to build the window | 22 | `.nvmrc`, the CI |
| Python, for the catalog's check | 3.10 | [testing.md](testing.md#what-a-change-runs-before-it-is-committed) |
| MongoDB | 4.2 | [D11](decisions.md#d11--the-official-drivers-and-the-oldest-servers-they-serve) |
| Search indexes | Atlas, an Atlas local deployment, or MongoDB Community 8.3 with `mongot` | the `index.` cards |
| Redis | 6.2; `COMMAND DOCS` and functions need 7.0 | D11, the `console.` cards |

Windows comes first ([D25](decisions.md#d25--windows-first-then-macos-and-linux)); the CI builds and tests all three
from the first milestone.

## What the rest of the program sees

| Area | What the features and the window see | Behind it |
| --- | --- | --- |
| The window and its frame | the islands inside one window; `window.` cards | `core/app/src/tauri_shell.rs`, `core/app/src/shell.rs` |
| The bridge | the Tauri commands of `core/app/src/bridge.rs`, named in `src/ui/bridge/tauri.ts`, and the events of the channel `datardo:event` | Tauri's `invoke` and events; the capability `core/app/capabilities/default.json` |
| Files | a step `write`, `delete`, `create folder`; a question that picks a file or a folder | tokio's files in the core; `tauri-plugin-dialog` |
| The data folder | typed stores with versions | `core/storage`; the folder chosen by `core/app/src/data_folder.rs` |
| Secrets | `get`, `set`, `delete` by name, in the core only | `core/storage/src/secrets.rs`, AES-256-GCM with a key the keychain holds (`keychain.rs`, through `keyring`) |
| Clipboard, opening a folder or a link | steps of what follows a plan | `tauri-plugin-clipboard-manager`, `tauri-plugin-opener` |
| Notifications of the system, the tray | `runner.notify`, `window.tray` | `tauri-plugin-notification`; Tauri's tray icon (`core/app/src/tray.rs`) |
| One instance | `window.single-instance` | the lock `datardo.lock` of the data folder (`core/app/src/data_folder.rs`, `wake.rs`) |
| The theme of the system | `window.theme` | the window's theme in Tauri (`core/app/src/app.rs`) |
| Watching a queries folder | events of files added, changed, removed | not yet: the core reads the folder again each time it is asked for (`core/app/src/saved_queries.rs`) |
| Time | `context.now` | the core's clock, read by the runner only |

## Per system

| Need | Windows | macOS | Linux |
| --- | --- | --- | --- |
| The frame | no decorations (`decorations: false`): Datardo draws minimize, maximize and close; no snap layouts from a system's button | Tauri's overlay title bar with the title hidden: the traffic lights inset in the top bar, which leaves them room | no decorations: Datardo draws minimize, maximize and close |
| Dragging | the top bar is a drag region; its controls are not | the same | the same; resizing by the window's edges |
| The menu bar | none | the system's menu, with the standard application, Edit and Window menus | none |
| The key of commands | `Ctrl` | `Cmd` | `Ctrl` |
| The keychain that holds the key of the secrets | the Credential Manager | Keychain | the secret service (GNOME Keyring, KWallet); none on some sessions, and then [D26](decisions.md#d26--secrets-are-encrypted-with-a-key-of-the-systems-keychain-or-not-kept) applies |
| The data folder | `%APPDATA%\Datardo` | `~/Library/Application Support/Datardo` | `~/.config/Datardo` |
| The tray | the notification area | the menu bar's status item | the status notifier, where the desktop has one |
| Installers (`npm run tauri:build`) | NSIS installer, per user | `.dmg` | AppImage, `.deb` |
| Signing | none: SmartScreen warns ([D45](decisions.md#d45--the-installers-are-not-signed)) | ad-hoc only, not notarized: Gatekeeper warns (D45) | not needed |

`DATARDO_DATA` set to a folder makes Datardo use it as its data folder, which keeps a development instance and the
tests apart from an installed one; Datardo started from the sources (`npm run tauri:dev`, a debug build) uses `./.data`
of the sources when it is not set.

On macOS and Linux the data folder, every folder Datardo makes in it (`state/`, `saved-queries/`, `undo/`, `tasks/`)
and every file it writes there are readable only by the user: folders with the mode `0700`, files with `0600`, set
when they are made and not left to the user's `umask`. At each start, before anything is read, the core sets these
modes again on the data folder and on what it holds of Datardo's own (`core/storage/src/modes.rs`), so that files and
folders an older version made with the `umask`'s modes (often `0644` and `0755`) are closed too; a mode that cannot be
changed is said once in the Log and stops nothing. On Windows the folder
is in the user's profile, whose permissions already keep the other users out, and nothing is changed. A folder
`DATARDO_DATA` names is treated the same way (M37; [security](security.md#what-can-go-wrong), T25).

## The packaged application

The installers are Tauri's bundles, written by `npm run tauri:build` with the targets of `core/app/tauri.conf.json`:
one binary, which carries the window (`out/window`, built by Vite) and starts again with `--playground` for a
playground's run. There is no Node.js in it to start as something else, and no archive of code beside it to replace,
so the fuses the Electron application set ([security](security.md#what-can-go-wrong), T23) have no counterpart. Beside
it goes `notices.txt`, the licenses of every package of the window and every crate built in (R1.2), which `npm run
tauri:build` writes first (`scripts/notices.mjs`) and adds with `core/app/tauri.release.conf.json`. What
the page may load and ask is the policy of `tauri.conf.json` (`csp`) and the capability
`core/app/capabilities/default.json`.

## Networking

- **MongoDB**: the `mongodb` crate, with `rustls` for TLS; the CA, the client certificate and its key come from the
  connection's TLS options.
- **Redis**: RESP2 and RESP3 spoken by Datardo itself (`core/engines/src/redis`), RESP3 when the server speaks it,
  `rediss://` or the TLS options for TLS. Pub/Sub and the console each open a connection of their own to the server.
- **SSH tunnels**: `russh`, a local port forwarded to the connection's host, the server's key checked against the
  known hosts. The same code serves both engines (`core/engines/src/transport/tunnel.rs`).
- **The MCP server**: HTTP/1.1 on tokio, on `127.0.0.1`, port 37018 unless the setting says otherwise
  (`core/app/src/mcp`).
- **The check for a newer version**: one `GET` to `api.github.com` at start and once a day, from the core, unless
  `datardo.window.checkForUpdates` is off (`window.check-update`,
  [D44](decisions.md#d44--datardo-says-when-a-newer-version-exists-and-installs-nothing-by-itself)), through `reqwest`
  on the engines' `rustls` ([D83](decisions.md#d83--the-check-for-a-newer-version-uses-reqwest)).
- **Nothing else.** Datardo calls no service of its own, sends no usage data, and downloads nothing.

## Text

Everything is UTF-8. Key names and values of Redis are bytes and are never assumed to be text. Sorting names shown to
the user (connections, databases, collections) uses the system's locale; sorting that a stored file or a test depends
on uses code points.
