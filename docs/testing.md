# Testing

How Datardo is tested, where the tests live, and how the acceptance lines of a card become tests. The rules are R11
of [code-rules.md](code-rules.md); the choice of real servers over mocks is
[D24](decisions.md#d24--tests-against-real-servers-and-the-built-application-driven-through-its-window).

The core is Rust, and its tests are Cargo's, in each crate. The window is TypeScript, and its tests are Vitest's, in
`test/`. The TypeScript core of the Electron application and its tests are deleted
([D77](decisions.md#d77--the-rust-application-is-built-beside-the-electron-one-then-replaces-it)): the crates have
their ports.

## The kinds, from cheapest to most real

| Kind | Tests what | Where | How it runs |
| --- | --- | --- | --- |
| Unit | Every feature's function: what it asks, reads, refuses and plans for a given context; every derivation on its worked examples; every `parse` on recorded replies; `datardo-shared`; the reducer of the app's state. | `#[cfg(test)] mod tests` at the end of each module of `core/features/src` and `core/shared/src`, one module named after each card (`mod document_delete`); `core/shared/tests/` | `npm run test:rust` (`cargo test --workspace --lib --bins`), in seconds, with no server and no window |
| Runner | The runner with ports that record what they are sent: the order around a write, the guard, the confirmation's content, stopping at a failing step, the Log. | the modules of `core/runner/src`, with the fakes of `testing.rs` | `npm run test:rust` |
| Storage | Every stored file: written, read back, an older version migrated, a newer one left alone, a damaged one kept aside; the secret storage with and without a keychain. | the modules of `core/storage/src`, with recorded files in `test/fixtures/stored/` | `npm run test:rust`, in a temporary folder |
| Integration | Requests and steps against real servers: that a plan's steps do what the card says to a real collection or key, the undo history end to end, backups read by `mongorestore`'s format, the SSH tunnel, the core started on a data folder and driven as the window drives it, the playground's process. | `core/<crate>/tests/*.rs`: `engines`, `runner`, `app`, `playground` | `npm run test:rust:integration` (`cargo test --workspace --tests`) |
| Window | What the window computes and draws without the core: the Views, the texts, the mirror of the state, the bridge's codec, the tokens' contrast; and the matcher of `table.match` against a real MongoDB. | `test/unit/<area>/`, `test/unit/ui-bridge/`, `test/unit/theme/`; `test/integration/table/` | `npm test` (Vitest); `npm run test:integration` for the matcher |
| UI | The page built by Vite, driven as a user would in Playwright's WebKit and Chromium against the real core behind its test bridge: that a control with its `data-feature` starts its feature, what a page shows in each state, the keyboard alone, and axe-core on every page in both themes. | `test/ui/<area>/`, with `test/ui/app.ts` | `npm run test:ui` ([the test bridge](#the-windows-tests-through-the-test-bridge), D82) |

A test's name holds the identifier of the card it checks: in Rust its module, `mod document_delete { #[test] fn
refuses_on_a_read_only_connection() … }`, in TypeScript `describe('document.delete', () => { it('refuses on a
read-only connection', …) })`. `python scripts/check_catalog.py docs` reports a card with no test and a test whose
card is gone; in a Rust file, where the tests sit beside the code, only a module or a function named after the card
counts.

Build in a target folder of the Linux disk, not of a mounted Windows disk: `CARGO_TARGET_DIR=$HOME/.cache/datardo-target/<name>
cargo test -p <crate>`. One crate at a time is the quickest loop: `cargo test -p datardo-features document::`.

## The same JSON as the TypeScript

What crosses the bridge is the JSON the TypeScript core sent ([architecture](architecture.md#values)), so a module
ported to Rust is tested on the cases of its TypeScript:

- its unit tests are ported with it, from `test/unit/<area>`: one Rust test per `it`, its name the `it`'s words in
  snake case, in a module named after the `describe`. Where TypeScript compared values, the Rust test compares the
  JSON it gives with the JSON written in the test;
- where the TypeScript computed what is compared (a plan for many answers, the bytes of an archive, a value written
  in three layouts, the state after a scenario of events), `scripts/fixtures/<area>.ts` writes it once from the
  TypeScript, as JSON, into `core/<crate>/tests/fixtures/<area>/`: `node scripts/run-ts.mjs "$PWD"
  scripts/fixtures/<area>.ts <folder>`, then `npx prettier --write <folder>`. The first line of each script says how it
  is run. The fixtures are committed, so the Rust tests run without Node;
- the reducer of the app's state is tested on `core/shared/tests/fixtures/`: the initial state and a scenario that
  touches every event, each with the part of the state TypeScript's `reduce` left (`core/shared/tests/state_json.rs`).

The scripts that needed the deleted TypeScript core (those of `backup`'s restore, `transfer`'s summary, `home`,
`palette` and `tab`'s plans, and in M43 those of `aggregate`, `codegen`, `explain`, `schema`, `search`, `structure`
and `user`, whose TypeScript copies went) are deleted with it; the fixtures they wrote stay, as recorded files, and a change of
behavior changes them by hand, with its card. The scripts that remain write from the window's TypeScript.

## Throwaway servers

The integration tests start their own servers, on free ports, with no persistence, and stop them when the test
process ends (`core/engines/tests/common/mod.rs`, and the same in `core/app/tests` and `core/runner/tests`). A test
whose server is not given says so on its error output and passes without running; the CI never skips them.

- **MongoDB**: a standalone `mongod` and a single-node replica set (for sessions, transactions, change streams and the
  oplog), started from the binary `MONGOMS_SYSTEM_BINARY` names. Nothing is downloaded.
- **Redis**: `redis-server`, from `DATARDO_TEST_REDIS_BINARY` when set, else from the `PATH`. On Windows, where Redis
  has no build of its own, set `DATARDO_TEST_REDIS_URL` to a server that may be emptied (Redis in WSL or in Docker, or
  Memurai): the tests that empty a database use 14 and 15 of it and flush only those; the other tests use databases of
  their own and touch only their own keys there, since test files run at the same time.
- **SSH**: a server of `russh` started in the test process, with a key of `test/fixtures/ssh/`, in front of the
  throwaway servers (`core/engines/tests/tunnels.rs`).
- **TLS**: the certificates of `test/fixtures/tls/`.
- **The data folder**: a temporary folder for each test that starts the core, with the recorded files of
  `test/fixtures/stored/` copied in when a test starts from them.
- Each test uses a database (or a key prefix) named after itself and drops it at the end, so tests run in parallel.

The window's integration test (`npm run test:integration`, `test/integration/servers.ts`) starts a standalone
`mongod` the same way, from `MONGOMS_SYSTEM_BINARY`.

## Determinism

- The time is `context.now`, given by the test; no feature reads the clock (R3.1). The local time zone is
  `context.zone`, given too.
- The core's timers are tokio's: a test pauses the clock (`tokio::time::pause`, the feature `test-util`) and moves it.
- Generated values (test documents) take a seed.
- Recorded replies of servers (`test/fixtures/replies/`, `core/features/tests/fixtures/`) say in their name the
  server version they came from.
- UI tests run at a fixed viewport (1440 × 900), with the bundled fonts, animations off, and the data folder of
  `DATARDO_DATA` in a temporary folder of each test. They run headless.

## The window's tests through the test bridge

Playwright drives no web view of Tauri, so the UI tests start the real core without a window
([D82](decisions.md#d82--the-windows-tests-drive-the-real-core-through-a-test-bridge-with-playwright)):

- `cargo build -p datardo --features test-bridge` builds Datardo with the test bridge (`core/app/src/test_bridge`),
  which `tauri build` never has. `datardo --test-bridge` starts the core on the data folder of `DATARDO_DATA`, listens
  on `127.0.0.1` on a port of the system, and prints `DATARDO_TEST_BRIDGE <port>` on its output. It ends when its
  input closes, so that a test killed or ended without quitting it leaves no core behind.
- It serves the page Vite built (`out/window`, or the folder of `DATARDO_TEST_WINDOW`) on the same origin, with the
  security policy of `tauri.conf.json`, and carries the messages of Tauri's bridge: each command a `POST
  /bridge/<command>`, the core's events and the replies a stream of server-sent events (`GET /bridge/events`), in
  order. The page picks that transport when it runs outside Tauri (`src/ui/bridge/http.ts`), with the same codec.
- What the system around the window would do goes to the test shell (`test_bridge/shell.rs`): the window's acts,
  size, zoom and title, the files and links opened, the clipboard, the notifications, and the file dialogs, which
  answer from what the test gave. The test reads and sets them through `/test/…` (`/test/dialogs`,
  `/test/clipboard`, `/test/calls`, `/test/window`, `/test/event`, `/test/quit`), which the helpers of `test/ui/app.ts`
  call; the placement and the displays are fixed.
- `DATARDO_TEST=1` adds the test features and connections of the runner's specs (`test_bridge/features.rs`), and lets
  `DATARDO_TEST_UPDATE_ADDRESS` and `DATARDO_TEST_UPDATE_DELAY_MS` replace GitHub's address and the wait of
  `window.check-update`. `DATARDO_TEST_KEYCHAIN`, 64 hexadecimal digits, is the key a keychain would hold; without it
  no keychain encrypts, as on a system without one. Secrets stay in the core, as through Tauri.

`npm run test:ui` runs `playwright test`: its global setup (`test/ui/global-setup.ts`) runs `npm run window:build`
and builds the binary once (in `CARGO_TARGET_DIR` when it is set; `DATARDO_UI_NO_BUILD=1` skips both), then each test
starts its own core on its own data folder and opens the page in a new context of the browser. The projects are
`webkit`, the engine of the web views of Linux and macOS, and `chromium`, that of Windows (`--project=chromium` runs
one); the browsers are installed once with `npx playwright install webkit chromium`. Playwright's WebKit needs the
libraries of the system it was built for (on Linux, those of Ubuntu: `npx playwright install-deps webkit`). The
specs find MongoDB with `MONGOMS_SYSTEM_BINARY` and Redis at `DATARDO_TEST_REDIS_URL`, skipping what needs a server
that is missing.

The page of the kit (`src/ui/kit.html`, built beside the window's) draws every control of `src/ui/components` in
every state it has at rest (M45, D88). `test/ui/components/kit.spec.ts` checks in each project that the controls have
the sizes, radii and borders of the board *Kit A*, that the page passes the accessibility check in both themes and can
be used from the keyboard, and that it matches its screenshot of that project and system
(`test/ui/components/kit.spec.ts-snapshots`). A project whose screenshot is missing, or a change of the kit that is
meant, writes them again with `npx playwright test test/ui/components --project=<name> --update-snapshots`; the
screenshots are compared within a project, never across engines, whose fonts are drawn differently. A select of the
kit is no `<select>`: the specs choose in it with the helpers of `test/ui/controls.ts` (`chooseOption`,
`expectChosen`, `optionNames`) instead of Playwright's `selectOption` and `toHaveValue`.

What this does not drive is the web view itself, Tauri's IPC and the frame of the window: those are checked by hand
before a release, as below, and the specs that need them say so with `test.skip` (*D82: checked by hand on the Tauri
application*): the menu bar, minimum size and background of the window (`window/frame.spec.ts`), and the size and
place it opens with again (`window/remember.spec.ts`).

## From a card to a test

Each card ends with acceptance lines. A line becomes a test of the cheapest kind that can check it:

- what a feature asks, refuses or plans: a unit test of its function, comparing the plan's steps as
  `runner.step-text` writes them with the card's **Plan**;
- what ends up in a deployment: an integration test that runs the plan with the real runner and reads the server
  after;
- what is seen: a UI test.

A refusal is tested by its code, never by its message. A milestone is done when every acceptance line of its cards
has a test and the tests pass ([roadmap](roadmap.md)).

## Special suites

- **Types survive** (R5.5): one document with a value of every BSON type is taken through each path that reads and
  writes (the cell editor, the document tab, copy as and paste, export and import in each format, copy to another
  collection, backup and restore, the comparison, undo) and compared type by type. One key of every Redis type with
  bytes that are not text is taken through edit, copy, export and import, and undo.
- **Read-only** (R5.2): a table lists every Operation card that writes to a deployment; one test per card runs it on a
  read-only connection and checks the code `/read-only` and that the server received nothing. The table is built from
  the catalog, so a new write card without its test fails.
- **mongosh syntax**: `query.parse` and `query.format` are tested against each other (what one writes the other
  reads back to the same value) on generated values of every type, with a seed.
- **mongodump's formats**: archives and folders written by Datardo are read by the recorded behavior of
  `mongorestore`, and files recorded from `mongodump` of several versions are read by Datardo.
- **Performance**: the scenarios of [quality.md](quality.md), run on the CI's reference machine by `npm run
  test:performance`, not on every commit.

## What a change runs before it is committed

```bash
npm run check                    # the TypeScript's checks and unit tests, then npm run check:rust
npm run check:rust               # rustfmt, the crates' layers, cargo deny, clippy, the crates' unit tests
npm run test:rust:integration    # when it touches an engine, the runner, storage, the app or the playground
npm run test:integration         # when it touches the window's matcher (table.match)
npm run test:ui                  # when it touches what the window shows or the core it drives
```

`npm run check` also runs clippy and the unit tests of `datardo` with the feature `test-bridge`.

`npm run check:rust` runs `scripts/check-rust.mjs`: `cargo fmt --all --check`; `scripts/crate-layers.mjs`, which
reads `cargo metadata` and fails on a crate that uses what its layer may not (R1.1, R1.3 to R1.5, R12.1); `cargo deny
check licenses`, with the allowed list of `deny.toml`; `cargo clippy --workspace --all-targets --locked -- -D
warnings`; `cargo test --workspace --lib --bins` and the tests of `datardo-shared`. `cargo deny` is installed with
`cargo install cargo-deny --locked`.

`npm run check` also includes `python scripts/check_catalog.py docs`, which runs `catalog.py docs` with `--sources
src,core --tests test,core`, the commands of `src/features/commands.ts` and of each area's `commands.ts` and
`core/features/src/<area>/commands.rs`, and `--settings resources/settings.schema.json`, and leaves out what the cards
not yet *Built* in the index would require: a card's elements, codes, test and commands are required from the end of
its milestone. The CI runs all of these on Windows, macOS and
Linux for every pull request.

## What no test reaches

Checked by hand before a release, on each system, in the dark and in the light theme:

- the installer: a first install, an install over the previous version with its data folder kept, an uninstall; the
  first start of the Tauri application on the Electron application's data folder (D77);
- the frame: dragging, snapping, maximizing, full screen, several monitors with different scaling, the window coming
  back on screen after a monitor is removed;
- the window in each system's web view, macOS above all, and Tauri's IPC, which the UI tests do not drive (D82);
- a screen reader (NVDA on Windows, VoiceOver on macOS) through the first run, adding a connection, running a query
  and deleting a document; the automated check finds missing names and poor contrast, not whether the order makes
  sense;
- a system without a keychain (a Linux session without a secret service): Datardo says so and writes no secret;
- the tray, and a scheduled task that runs while the window is closed;
- the MCP server from one real client, with `datardo.mcp.readData` on and off;
- a connection through a real bastion, and one to Atlas.
