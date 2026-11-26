# The port to Rust

*Replaced.* What this page said that still holds is now in the pages that last: the crates and their layers, and
the rule of the same JSON, in the [architecture](architecture.md#values); the rules of the code and their checks in
the [code rules](code-rules.md) (`npm run check:rust`); a feature as `datardo_shared::feature` has it in the
[feature contract](feature-contract.md); the tests of each crate, the servers and the fixtures written from the
TypeScript in [testing](testing.md). The page stays, as the record of how the port was done, until the TypeScript
core is deleted; while areas are still ported, its last two sections still say how (`python scripts/port_rounds.py`
and the line ``//! Ported from `src/features/<path>.ts` ``).

Datardo's core moves from TypeScript on Electron to Rust on Tauri 2
([D75](decisions.md#d75--tauri-2-with-a-core-in-rust-the-window-stays-react) to
[D79](decisions.md#d79--the-crates-of-the-core)). This page is how the port is done, on the branch `rust`
([D77](decisions.md#d77--the-rust-application-is-built-beside-the-electron-one-then-replaces-it)); it is replaced by
the architecture and the code rules once the port is complete.

## What moves and what stays

| TypeScript, today                                       | Rust, on `rust`                                         |
| ------------------------------------------------------- | ------------------------------------------------------- |
| `src/shared` (types, values, the reducer of the state)  | `core/shared` (`datardo-shared`)                        |
| `src/features`: the Operations, the Reads, what they use | `core/features` (`datardo-features`), one module an area |
| `src/engines` (MongoDB, Redis, TLS, SSH tunnels)        | `core/engines` (`datardo-engines`)                      |
| `src/storage` (the data folder, the secret storage)     | `core/storage` (`datardo-storage`)                      |
| `src/runner`                                            | `core/runner` (`datardo-runner`)                        |
| `src/main`, `src/preload` (Electron)                    | `core/app` (`datardo`, the Tauri application)           |
| the playground's process (`node:vm`)                    | `core/playground` (QuickJS, a process of its own)       |
| `src/ui`                                                | stays, built by Vite, reaching the core through `src/ui/bridge` |

The window keeps calling, while it draws, the TypeScript it calls today: the Views, the texts, the types, the
tokenizers of the editor and the mirror of the app's state
([D76](decisions.md#d76--every-feature-is-a-rust-function-the-window-draws)). Those files of `src/features` and
`src/shared` stay; what only the main process used is deleted once its Rust port runs.

## The one rule: the same JSON

The window is not rewritten. Whatever crosses the bridge (the app's state and its events, the result of a Read, a
question, a notification) must be **exactly the JSON the TypeScript core sends today**: the same field names, the same
`kind` tags, a field that TypeScript leaves out left out. The TypeScript types are the specification; the Rust types
mirror them.

- Structs: `#[serde(rename_all = "camelCase")]`; an optional field is `Option<T>` with
  `#[serde(default, skip_serializing_if = "Option::is_none")]`.
- Unions tagged by `kind`: `#[serde(tag = "kind", rename_all = "kebab-case")]` (or `lowercase`, as the tags are
  written). Unions of string literals: a plain enum with `rename_all`.
- A JavaScript `number` is `f64` unless it is always a whole count (then `u32`, `u64`, `i64`); write whole numbers
  as integers (`datardo_shared::json::js_number`, `serialize_js_number`): `3`, never `3.0`.
- `Uint8Array` is `datardo_shared::json::Bytes`; `bigint` is `datardo_shared::json::BigInt`. Both cross as tagged
  objects that `src/ui/bridge/codec.ts` turns back.
- What the TypeScript took from JavaScript itself (`String(number)`, `toFixed`, `Number(text)`, `parseInt`,
  `JSON.stringify` and the order of an object's keys, `Date.parse` and `toISOString`, lengths and slices in UTF-16
  code units, `localeCompare`, `TextDecoder`, `encodeURIComponent`, `btoa` and `atob`) is `datardo_shared::js`; a
  port writes none of its own.
- JSON values are `datardo_shared::json::Json` (`serde_json::Value` with the order of keys kept). MongoDB values are
  canonical Extended JSON, as in TypeScript.
- An object used as a record (`Readonly<Record<string, T>>`) is `BTreeMap<String, T>` when its order does not matter
  to the window, `IndexMap`-like `JsonObject` when it does.

## Features

A feature is an `OperationFeature` or a `ReadFeature` of `datardo_shared::feature`, with plain functions:

- `plan(&Context, &Answers) -> Decided<Outcome>`;
- `request(&Context, &Json) -> Decided<ReadStart>`, `parse(&[Reply], &Json) -> Decided<Json>`, `after`.

What the TypeScript's `Date` read from its process, the local time zone, is `context.zone` (a
`datardo_shared::zone::LocalZone`, which the application reads from the system); a pure helper that writes a local
time takes a `&LocalZone`, never an offset.

What threw in TypeScript returns `Err(Failure)`. A refusal stays an `Outcome::Refuse`, its code written whole:
`refuse("document.delete/read-only", …)`. Each area's module exports `pub fn features() -> Vec<RunnableFeature>`, and
`registry.rs` lists the areas. A Derivation is a plain public function. The texts of the interface are copied word for
word from the TypeScript (`text.ts` files), as `const` or functions.

## Code

- Edition 2024, `cargo fmt` (width 120), `cargo clippy --all-targets -- -D warnings` clean.
- No `unsafe`. No `unwrap`, `expect` or `panic!` outside tests: return a `Failure`, or prove it cannot happen with a
  pattern.
- `shared` and `features` are pure: no driver, no Tauri, no clock, no file, no environment, no thread.
- Comments say what and why, as in the TypeScript, in English; every public item has a doc comment.
- Identifiers are written whole, never built from parts.
- Dependencies: only those of D79 and those the main session has added to `Cargo.toml` of the workspace. A crate that
  is missing is asked for, not added.

## Tests

The unit tests of what is ported are ported with it, from `test/unit/<area>`: one Rust test per `it`, its name the
`it`'s words in snake case, in a module named after the `describe` (the card's identifier, `document_delete`). Where
TypeScript compared values, compare the JSON the Rust gives with the JSON written in the test. Integration tests
(`test/integration`) are ported per crate, against the servers [testing](testing.md) says how to find.

Build in a target folder of your own on the Linux disk, not on `/mnt/d`:
`CARGO_TARGET_DIR=$HOME/.cache/datardo-target/<your branch> cargo test -p <crate>`.

## Work in parallel

Each piece is built by an agent in a worktree of its own, on a branch from `rust`, committed there with one imperative
sentence per commit; the main session merges into `rust`. An agent touches only the files of its piece; a change it
needs elsewhere (a type of `shared`, a dependency) is said in its report.

## Rounds of the features

The files of `src/features` import one another across areas, so they are ported in rounds: in each round, an area
takes the files whose imports are already ported (or taken by the same area in the same round), and areas are grouped
into batches for one agent each. `python scripts/port_rounds.py` prints the next round; it knows a file is ported when
a Rust module begins with the line ``//! Ported from `src/features/<path>.ts` `` (one line per file the module ports).

- `src/features/<area>/<path>.ts` becomes `core/features/src/<area>/<path>.rs`, dashes as underscores; a file named
  `index.ts` becomes the folder's `mod.rs`; a name that is a Rust keyword takes a trailing underscore (`type_.rs`).
- The first round that ports a file of an area writes its `mod.rs` and the line `pub mod <area>;` in `lib.rs`; later
  rounds add their modules to it. The area's `features()` is written with its `index.ts`, and then listed in
  `registry.rs`.
- The unit tests of a file go at the end of its module, in `#[cfg(test)] mod tests`; the helpers of
  `test/unit/<area>/context.ts` and the like go in the area's `#[cfg(test)] pub(crate) mod testing`.
