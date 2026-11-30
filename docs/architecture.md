# Architecture

How Datardo's code is organized, what may use what, and how a click becomes an effect. Datardo is a Tauri 2
application: its core is Rust, its window is React drawn by the system's web view
([D75](decisions.md#d75--tauri-2-with-a-core-in-rust-the-window-stays-react) to
[D79](decisions.md#d79--the-crates-of-the-core)). The rules that keep this shape are in [code-rules.md](code-rules.md);
the shape of a feature is in the [feature contract](feature-contract.md); the commands to build and test are in
[testing.md](testing.md).

The Rust application replaced the Electron one, whose core was the TypeScript of `src/main`, `src/runner`,
`src/engines`, `src/storage` and `src/preload`
([D77](decisions.md#d77--the-rust-application-is-built-beside-the-electron-one-then-replaces-it)); both are deleted, but for the runtime of the playground in `src/main/playground`, which
the Rust application runs in QuickJS.

## What "dependencies from a list" means

A dependency is any crate or package that ends up in the application. Only the crates decision
[D79](decisions.md#d79--the-crates-of-the-core) lists may be used, from `Cargo.toml` of the workspace, each by the
crates that may use it: the drivers (`mongodb`, `bson`, `russh`, `rustls`) only in `datardo-engines`, Tauri and its
plugins only in the application (`core/app`), QuickJS (`rquickjs`) only in `datardo-playground`, the keychain and the
ciphers only in `datardo-storage`. The window keeps the packages of
[D22](decisions.md#d22--dependencies-from-a-list-with-their-licenses-checked) that draw (React, Radix, CodeMirror,
Chart.js), only in `src/ui`, and gains `@tauri-apps/api`. Everything is built into the binary; nothing is downloaded
when Datardo runs. Tools of the build and of the tests (Cargo, rustfmt, Clippy, `cargo deny`, TypeScript, Vite,
ESLint, Vitest) are not dependencies in this sense, and are pinned by the lockfiles like the rest.

## Context

*C4 level 1: who and what Datardo talks to.* The boxes in **Not trusted** send Datardo data it must not run or believe
blindly; the [security page](security.md) starts from this picture.

```mermaid
flowchart LR
  user([Person: developer or database administrator])
  ai([The person's AI assistant<br/>Claude Code, Copilot, Cursor])
  subgraph machine [The user's machine]
    datardo[Datardo<br/>desktop application: Tauri, a core in Rust, a window in React]
    keychain[(System keychain<br/>Credential Manager, Keychain, secret service)]
    data[(Data folder<br/>settings, connections, undo history, tasks)]
    files[(The user's files<br/>backups, exports, imports, queries folders, playgrounds)]
  end
  subgraph untrusted [Not trusted]
    mongo[MongoDB deployment<br/>standalone, replica set, sharded, Atlas]
    redis[Redis server<br/>standalone or replica]
    ssh[SSH server<br/>bastion]
    mongot[mongot<br/>Atlas Search]
  end
  user -->|clicks, keys, mongosh text, Redis commands| datardo
  ai -->|MCP over HTTP on 127.0.0.1, bearer token| datardo
  datardo -->|the key that encrypts the secrets| keychain
  datardo -->|reads and writes, versioned files| data
  datardo -->|reads and writes when asked| files
  datardo -->|MongoDB wire protocol, TLS optional| mongo
  datardo -->|RESP2 or RESP3, TLS optional: commands, Pub/Sub, redis-oplog events| redis
  datardo -->|SSH tunnel, host key checked| ssh
  ssh -->|forwarded port| mongo
  ssh -->|forwarded port| redis
  mongo -->|search index commands| mongot
```

## Containers

*C4 level 2: the pieces that run separately, and what passes between them.*

```mermaid
flowchart TB
  subgraph app [Datardo]
    core[The core<br/>Rust on tokio: the runner, the engines, storage, the scheduler]
    bridge[The bridge<br/>Tauri commands, and the channel datardo:event]
    window[The window<br/>a page of the system's web view: React, CodeMirror 6]
    blocking[Blocking threads<br/>heavy pure work: the analysis of a sample]
    playground[Playground process<br/>Datardo started with --playground: QuickJS; one per run]
    mcp[MCP server<br/>inside the core: HTTP on 127.0.0.1:37018]
  end
  window -->|intents, answers: invoke| bridge
  bridge -->|JSON, values as canonical Extended JSON or tagged bytes| core
  core -->|events of the state, results, questions, progress| bridge
  core -->|a task and its input| blocking
  blocking -->|the result, between batches the cancellation| core
  core -->|the script, the replies of the database: lines of JSON| playground
  playground -->|calls to the database, printed lines, results| core
  core --- mcp
  core -->|drivers| servers[(MongoDB, Redis)]
  core -->|versioned files, atomic writes| disk[(Data folder)]
  assistant([AI assistant]) -->|HTTP, bearer token| mcp
```

The MCP server is the core's (`core/app/src/mcp`): HTTP/1.1 on tokio, written by hand, each request checked and each
message answered by the pure functions of `core/features/src/mcp`, as the Electron application's server did with
Node's `http` module, so that an MCP client sees the same server.

Levels 1 and 2 change rarely: update them in the commit that adds an external system or a running piece. Level 3 is
the crates below; level 4 is the code.

## Crates and folders

```
Cargo.toml      The workspace: its members, the crates of D79 (workspace.dependencies), its lints.
deny.toml       The licenses `cargo deny` allows (R1.2).
core/
  shared/       datardo-shared. Pure, used by every crate. The feature contract (feature.rs), the requests to
                engines, the questions, the targets and identifiers, the app's state and the one function that
                changes it (state/), the messages of the bridge (bridge.rs), JSON as the window reads it (json.rs),
                what JavaScript itself did that the JSON must keep (js/), the local time zone (zone.rs).
  features/     datardo-features. Pure. One module an area of the catalog, ported from src/features/<area>; each
                area lists its runnable features in features(), and registry.rs gathers them. command.rs and the
                commands.rs of each area declare the commands.
  engines/      datardo-engines. The only crate with a driver. The Engine interface (engine.rs) and the engines
                behind one interface (service.rs); mongodb/ (the driver and BSON) and redis/ (RESP2 and RESP3,
                spoken by Datardo itself); transport/ holds what engines share: TLS, the SSH tunnel, secrets masked
                in errors.
  storage/      datardo-storage. The data folder: versioned JSON files written atomically and privately, their
                migrations, the secret storage and its key in the keychain, what the Electron application kept,
                read once.
  runner/       datardo-runner. Carries out what features return: questions, reads, refusals, the confirmation,
                recording the undo, the steps, publishing for redis-oplog, the Log, work in progress, cancellation.
                It reaches everything else through its ports (ports.rs).
  playground/   datardo-playground. The process of a playground's run: QuickJS with the playground's runtime
                (runtime/, bundled from TypeScript), and the messages between that process and the core.
  app/          datardo, the application. Tauri: start, one instance, the window and its frame, the bridge
                (bridge.rs), the core behind it (real_core.rs), the runner's ports wired to the engines, storage and
                the window (ports.rs), the app steps of each area (actions/), the scheduler of tasks, the tray.
                tauri.conf.json and capabilities/ say what the page may do.
src/
  ui/           The window. shell/ draws the window (top bar, rail, explorer, main island, inspector island,
                status line, dialogs, notifications); pages/ has one folder per area that has a page; components/
                has the pieces pages share (editor, tree) and the kit of controls every page draws with (D88);
                kit/ is the page that shows the kit; theme/ has the tokens and the themes; state/ mirrors the
                core's state; bridge/ reaches the core (tauri.ts, and codec.ts for bytes and big integers).
  features/,    The TypeScript the window calls while it draws (D76): the Views, the texts of the interface, the
  shared/       types of what crosses the bridge, the tokenizers of the editor, the reducer of the mirror.
  main/         playground/ only: the runtime of a playground's script (script.ts and what it uses), which
                scripts/build-playground-runtime.mjs bundles for QuickJS into core/playground/runtime/runtime.js.
resources/      settings.schema.json, the icon font, the application's icons.
test/           The window's tests: unit/; integration/, the matcher of table.match against a real MongoDB; ui/,
                the UI tests, Playwright's, which drive the page against the real core through its test bridge
                (D82); fixtures/ (recorded replies, old stored files), which the
                Rust tests read too.
scripts/        check.mjs runs every check, check-rust.mjs those of the Rust core, crate-layers.mjs the layers of
                the crates; catalog.py checks the catalog and writes its index; roadmap.py writes the roadmap's lists
                of cards; fixtures/ writes, from the window's TypeScript, the JSON the Rust tests compare with;
                build-playground-runtime.mjs bundles the playground's runtime.
docs/           These documents.
```

### Who may use whom

```
                 ┌──────────► features ──────► shared
app ──► runner ──┘                               ▲
 │                                               │
 ├──► engines ───────────────────────────────────┤
 ├──► storage ───────────────────────────────────┤
 ├──► playground                                 │
 └──► features, shared ──────────────────────────┘

ui (TypeScript) ──► the bridge ──► app
```

- `shared` uses no crate of the project, and only pure crates (`serde`, `serde_json`, `base64`).
- `features` uses `shared` only: no driver, no Tauri, no tokio, no clock, no file, no environment, no thread. It runs
  the same in the core and in a test.
- `engines` uses `shared`, and is the only crate that uses a driver. It never uses Tauri. An engine never uses another
  engine.
- `storage` uses `shared`, and is the only crate that uses the keychain and writes to the data folder.
- `runner` uses `shared` and `features`, never an engine, storage or Tauri: what it reaches goes through its ports,
  which `app` gives it and the tests fake. It is the only part of the core that asks an engine to write, and it knows
  no feature by name: it looks them up by identifier.
- `playground` uses no crate of the project. It is the only crate that uses QuickJS.
- `app` is the only crate that uses Tauri. It wires the others together and holds no feature's logic.
- The window reaches the core only through the bridge: the Tauri commands of `core/app/src/bridge.rs`, named whole in
  `src/ui/bridge/tauri.ts`, and the events of the channel `datardo:event`. Its capability
  (`core/app/capabilities/default.json`) lets the page ask nothing else of Tauri but to hear those events and to move
  the window; the dialogs, the opener, the clipboard and the notifications are the core's only. In TypeScript,
  `src/ui` imports `src/features` (the Views and the texts) and `src/shared`, nothing else; `src/features` imports
  `src/shared` only; the playground's runtime (`src/main/playground`) imports both; nothing in `src` imports a
  driver.

A crate that breaks these fails the check `scripts/crate-layers.mjs`, which reads `cargo metadata`
([R1.3](code-rules.md#r1--dependencies-and-layers)); an import of the window that breaks them fails
dependency-cruiser.

## From an action to its effect

1. The user clicks a control that carries `data-feature="document.delete@row-menu"`, or runs a command, or an AI
   assistant calls a tool. The window sends an **intent** through the bridge: the feature's identifier, the place,
   and the target (the connection, the collection, the document's `_id`).
2. The runner builds the **context**, an immutable snapshot, and calls the feature's function.
3. The feature returns an outcome. For **ask**, the runner sends the question to the window, which shows a dialog and
   returns the answer. For **read**, the runner calls the Read feature's `request`, gives it to the engine, and passes
   the reply to its `parse`. Then it calls the feature again with what was learned.
4. For **refuse**, the window shows the message, the Log records the code, and nothing else happens.
5. For **run**, the runner checks the read-only guard, shows the confirmation the plan's danger asks for, saves what
   the undo history must keep, runs the steps through the engine one by one, writes each in the Log, and publishes
   for redis-oplog when the plan says so.
6. The runner does what the plan says follows: it reads again what the open pages show, and sends a notification.
7. The core changes its state through the one reducer of `datardo_shared::state`, and sends each event on
   `datardo:event`. The window reduces it into its mirror of the state, and computes its views again from it.

Nothing in this flow is particular to a feature: a new feature is a new function and a new card.

## Processes and threads

| What | Runs in | Talks to the others by |
| --- | --- | --- |
| The runner, the engines, storage, the scheduler, the MCP server | the core: Datardo's process, on tokio's runtime | function calls and tasks of the runtime; the bridge to the window |
| Drawing, typing, the views | the window: a page of the system's web view (WebView2 on Windows, WKWebView on macOS, WebKitGTK on Linux) | the bridge: intents and answers out, events and results in |
| The analysis of a sample, and heavy pure work like it | a blocking thread of tokio's pool | the input; a cancellation token it looks at between batches; the result |
| A query, a scan, a step | a task of the core, awaiting the engine | a `CancellationToken` to cancel |
| The code of a playground | a process of its own: the Datardo binary started again with `--playground` for the run, ended by **Stop** ([D78](decisions.md#d78--the-playground-runs-in-quickjs-in-a-process-of-its-own)) | lines of JSON: each call to the database goes to the core, which runs it through the engine |

The window never waits for the core: every call through the bridge is asynchronous, and anything that can take longer
than a moment shows as work in progress. The threads that answer the bridge never block: blocking work goes to the
blocking pool.

## State

- The **app's state** lives in the core: the saved connections and their states, the open tabs and their groups, the
  pins, the settings, the work in progress, the notifications. It changes only through `reduce(state, event)` of
  `datardo_shared::state`, a pure function, and each event is sent to the window, which reduces it into its mirror
  with the TypeScript of `src/shared/state`. Tests on the same cases keep the two reducers equal.
- The **window's own state** is what is lost without harm: what is hovered, where a list is scrolled, the text being
  typed in a field before it is run.
- The **results** of reads (the documents of a page, the keys of a scan) are sent to the window for the tab that asked
  and are not kept in the core. A continuing read keeps only what its next call needs, while it goes on or can resume
  (a scan's cursor, its counters and the names it found, [D84](decisions.md#d84--a-read-can-go-on-in-the-core-call-after-call)),
  until the tab closes.
- What is **persisted**, and how, is in [data.md](data.md).

## Values

Whatever crosses the bridge (the app's state and its events, the result of a Read, a question, a notification) is
**the JSON the TypeScript core sent**: the same field names, the same `kind` tags, a field that TypeScript left out
left out. The TypeScript types of `src/shared` are what the window reads; the Rust types mirror them.

- MongoDB values cross as canonical Extended JSON, so that `Int32` and `Double`, `Long` and `Decimal128` stay apart.
  The window formats them as mongosh syntax. Documents are read from the driver without promoting values.
- Redis values cross as bytes (`datardo_shared::json::Bytes`), and big integers as `datardo_shared::json::BigInt`:
  both as tagged objects that `src/ui/bridge/codec.ts` turns back into `Uint8Array` and `bigint`. The window decides
  how to show bytes (`value.format`): text, JSON or hexadecimal.
- A whole number is written as one (`3`, never `3.0`), as JavaScript writes it (`datardo_shared::json::js_number`).
- What the TypeScript took from JavaScript itself (`String(number)`, `toFixed`, `JSON.stringify` and the order of an
  object's keys, `Date.parse` and `toISOString`, lengths and slices in UTF-16 code units, `localeCompare`,
  `encodeURIComponent`, `btoa`) is `datardo_shared::js`; no crate writes its own. JSON values are
  `datardo_shared::json::Json`, `serde_json::Value` with the order of keys kept.
- Text from the user (a filter, a pipeline, a command line) crosses as text and is parsed in the core, by one Rust
  parser. It is never evaluated. The window keeps a TypeScript tokenizer of the same syntax only to color and
  complete it in the editor, tested on the same cases.

## Drawing

React draws the window, in the system's web view. A page is a component that takes the result of its View function
and draws it, and sends intents; it holds no rule of the product. Tables draw only the rows on screen. Every color,
radius, space and font size is a token of `src/ui/theme/tokens.css`; a theme and the color of a connection are sets of
tokens. Icons come from the Codicons font. The editor is CodeMirror 6, with one set of extensions for mongosh syntax
and one for Redis commands. Vite builds the window into `out/window`, which the binary carries.

## Long work and cancellation

Every read and every step has a time limit, named on its card, and takes a `CancellationToken`. Work on many items
runs in batches and checks for cancellation between them; a cancelled plan stops after the batch in progress and says
how far it went. Work in progress is part of the app's state, so the status line shows it and **Cancel** reaches it.

## Where things are

| You want to change | Look in |
| --- | --- |
| What a feature asks, refuses or runs | `core/features/src/<area>/<action>.rs`, and its card in `docs/features/<area>.md` |
| What a page shows | its View in `src/features/<area>/`, its component in `src/ui/pages/<area>/`, the tokens in `src/ui/theme/` |
| The window's frame, the islands, dialogs, notifications | `src/ui/shell/`; the frame per platform in `core/app/src/tauri_shell.rs` |
| How a command is sent to MongoDB or Redis | `core/engines/src/mongodb/`, `core/engines/src/redis/` |
| TLS options, the SSH tunnel | `core/engines/src/transport/` |
| The confirmation, the order of what happens around a write | `core/runner/src/` |
| What an app step does | `core/app/src/actions/<area>.rs` |
| mongosh syntax, Extended JSON, how bytes cross | `core/shared/src/`, `core/features/src/query/` |
| A stored file, its version, a migration | `core/storage/src/`, and [data.md](data.md) |
| A command, its title, its key | `core/features/src/<area>/commands.rs` |
| A setting | `resources/settings.schema.json`, and [features/settings.md](features/settings.md) |
| A tool of the MCP server | `core/features/src/mcp/`; served by `core/app/src/mcp/` |
| The messages between the window and the core | `core/shared/src/bridge.rs`, `core/app/src/bridge.rs`, `src/ui/bridge/` |
| A crate, its dependencies | `Cargo.toml`, the crate's `Cargo.toml`, [D79](decisions.md#d79--the-crates-of-the-core) |
