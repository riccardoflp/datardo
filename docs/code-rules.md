# Code rules

The rules Datardo's code follows, numbered so that a review can cite them. Each says where it comes from and how it is
checked: *Enforced* by a command that fails when the rule is broken, or *Review* when only a reader notices. The table
at the end lists what each check enforces; everything else is checked by review.

The core is Rust, in the crates of `core/`; the window is TypeScript and React, in `src/ui` and the files of
`src/features` and `src/shared` it calls ([architecture](architecture.md)). A rule says its form for each side when
the two differ. While the Electron application's core is still in the repository
([D77](decisions.md#d77--the-rust-application-is-built-beside-the-electron-one-then-replaces-it)), the TypeScript
rules hold for it too.

A change that needs to break a rule changes this page first, in its own commit, with the reason. The commands are in
[testing.md](testing.md); `npm run check` runs every check, those of the Rust core through `npm run check:rust`.

## R1 — Dependencies and layers

- **R1.1** What runs in the core is the crates of `[workspace.dependencies]` in `Cargo.toml`, which are those of
  [D79](decisions.md#d79--the-crates-of-the-core); each crate of the core takes its dependencies from there
  (`workspace = true`). What runs in the window is the packages of `package.json`'s `dependencies`, which are those of
  [D22](decisions.md#d22--dependencies-from-a-list-with-their-licenses-checked) that draw. Adding one is a decision
  recorded there, in the same commit. *Source: project choice.* *Enforced: `scripts/crate-layers.mjs` compares the
  crates each crate uses with D79's list; `scripts/own-checks.mjs` compares `dependencies` with D22's.*
- **R1.2** Every dependency, direct or not, has a license of the allowed list of D22, comes from crates.io or the npm
  registry, and is pinned by `Cargo.lock` or `package-lock.json`; the crates may also have the licenses
  [D81](decisions.md#d81--the-licenses-the-crates-of-tauri-and-of-the-drivers-bring) adds, for every crate or only for
  the crates it names. The notices of what is built in are shipped. *Source: the SPDX license list; project choice for the list.* *Enforced: `cargo deny check
  licenses` (`deny.toml`); license-checker `--onlyAllow`; `--locked` and `npm ci`.*
- **R1.3** Crates use only the crates of the project the [architecture](architecture.md#who-may-use-whom) allows:
  `shared` none; `features` only `shared`; `engines` only `shared`; `storage` only `shared`; `runner` `shared` and
  `features`; `playground` none; `app` all of them. A dependency of the tests only (`[dev-dependencies]`) is not a
  layer. In the window, `src/ui` imports only `src/features` and `src/shared`. *Source: project choice.* *Enforced:
  `scripts/crate-layers.mjs`, from `cargo metadata`; dependency-cruiser for the TypeScript.*
- **R1.4** A driver (`mongodb`, `bson`, `russh`, `rustls`) is used only by `datardo-engines`; Tauri and its plugins only
  by the application (`core/app`); QuickJS (`rquickjs`) only by `datardo-playground`; the keychain and the ciphers only
  by `datardo-storage`; React, Radix and CodeMirror only by `src/ui`. *Source: project choice.* *Enforced:
  `scripts/crate-layers.mjs`; dependency-cruiser.*
- **R1.5** `datardo-shared` and `datardo-features` are pure: they link no runtime (`tokio`), no driver, no Tauri and no
  crate of files, network or randomness, not even through another crate, and they call nothing of `std` that reads a
  file, the network, the environment or the clock, or that starts a thread or a process; only their tests may read
  the files they record. They run the same in the core and in a test. The TypeScript the window calls uses no Node API and no global of a runtime. *Source: project
  choice.* *Enforced: `scripts/crate-layers.mjs` (what they link); Clippy's `disallowed_methods` and
  `disallowed_types`, listed in `core/shared/clippy.toml` and `core/features/clippy.toml`; ESLint
  (`no-restricted-globals`, `no-restricted-imports`) on the TypeScript.*

## R2 — Features are functions

- **R2.1** Every Operation, Read and Derivation card the core carries out is one module,
  `core/features/src/<area>/<action>.rs` (dashes as underscores; a name that is a keyword of Rust ends with `_`, as
  `type_.rs`), whose doc comment starts with the identifier (`//! Feature: document.delete.`). An Operation is an
  `OperationFeature` with its `plan`, a Read a `ReadFeature` with its `request` and `parse`, each listed in its area's
  `features()`; a Derivation is a public function named for its result. A View, and a Derivation only the window
  uses, are TypeScript, `src/features/<area>/<action>.ts`, with `/** Feature: … */`
  ([D76](decisions.md#d76--every-feature-is-a-rust-function-the-window-draws)). The machinery the cards of the runner
  area describe is in `core/runner`, as each of those cards says. *Source: the [feature contract](feature-contract.md);
  ISO/IEC/IEEE 29148 (traceable requirements).* *Enforced: `scripts/own-checks.mjs` checks the identifier of every
  Rust module named after a card, and matches the TypeScript modules with the cards.*
- **R2.2** A feature changes nothing itself. An Operation returns a plan, and only the runner runs its steps; no
  feature uses an engine, storage or Tauri. *Source: the feature contract.* *Enforced: R1.3, R1.5.*
- **R2.3** Every command the product registers is on the **Commands** line of exactly one card, and every command a
  card lists is registered, by `command("…", …)` in `core/features/src/<area>/commands.rs`. A command's identifier is
  its card's, or `area.action:variant`. *Source: ISO/IEC/IEEE 29148; project choice.* *Enforced: `catalog.py
  --commands`.*
- **R2.4** A change the user can see changes its card in the same commit; a new feature has its card before its
  code. *Source: project choice.* *Review; `catalog.py` checks the identifiers.*
- **R2.5** What the core runs is written once, in Rust: a file of `src/features`, `src/shared` or `src/main` is one
  the window (`src/ui/main.tsx`) or the playground's runtime (`core/playground/js/entry.ts`) loads, and a TypeScript
  module the Rust core has replaced is deleted with its tests (M43). *Source: D76, D77.* *Enforced: the rule
  `nothing-dead` of dependency-cruiser.*

## R3 — Purity and effects

- **R3.1** `datardo-shared` and `datardo-features` read no clock, no environment, no randomness and no global mutable
  state: the time is `context.now`, the local time zone `context.zone`, a seed is an argument. *Source: project
  choice.* *Enforced: Clippy's `disallowed_methods` (`SystemTime::now`, `Instant::now`, `std::env`) in those crates;
  `unsafe_code = "forbid"`, so no `static mut`; `scripts/crate-layers.mjs` (no `getrandom`, no `rand`); ESLint
  (`no-restricted-syntax` for `Date.now`, `new Date()`, `Math.random`) on the window's TypeScript.*
- **R3.2** Output that is compared or stored (the Log, files, the text of a plan, the JSON of the bridge) is
  deterministic: maps are iterated in a stated order, `BTreeMap` or the insertion order of `JsonObject`, never the
  order of a `HashMap`. *Source: project choice.* *Review.*
- **R3.3** The app's state changes only through `reduce(state, event)` of `datardo_shared::state`; the window's
  mirror only through the reducer of `src/shared/state`, which tests on the same cases keep equal to it. *Source:
  project choice.* *Review; the tests of `core/shared/tests/state_json.rs`.*

## R4 — Errors, refusals and the Log

- **R4.1** No error the user can cause reaches the window as a stack trace or a panic, or closes a page: it is a
  message in the product's words, with the server's own text under **Details**. *Source: project choice.* *Review;
  R12.1; the UI tests of the error states.*
- **R4.2** Every refusal the user can meet has the code `area.action/reason` of the feature that raises it, written
  whole where it is raised: `refuse("document.delete/read-only", …)`. The card lists its codes in **Refuses** as
  `/reason`. Tests check the code, not the message; the Log writes it; the message shows it under **Details**.
  *Source: RFC 9457 (a stable type for each problem); project choice for the form.* *Enforced: `catalog.py
  --sources`.*
- **R4.3** The Log writes each step with the identifier of the feature that planned it, `[document.delete]
  db.orders.deleteOne({ … })`, and each refusal with its code. The runner writes the prefix, not each feature.
  *Source: project choice.* *Enforced: a test of the runner that runs one plan and reads the Log.*
- **R4.4** A step that fails stops its plan; what ran before it stays, and the message says how far the plan went.
  *Source: Power of Ten, rule 7 (check every return value); project choice.* *Enforced: a test of the runner.*
- **R4.5** A failure of something that follows a write does not undo the write: an error while publishing for
  redis-oplog is a warning, shown at most every 30 seconds. *Source: Mongoster's behavior.* *Enforced: a test of the
  runner.*
- **R4.6** Nothing is caught and dropped: a `Result` is handled, turned into a refusal, a `Failure` or a message, or
  dropped with a comment that says why it is safe to go on (`let _ = …`). What the TypeScript threw is
  `Err(Failure)` in Rust. *Source: Power of Ten, rule 7.* *Enforced, partly: `unused_must_use`, an error under `-D
  warnings`; ESLint (`no-empty`, `no-floating-promises`) on the TypeScript; review.*

## R5 — Writes to a deployment

- **R5.1** Every write reaches a deployment as a step of a plan run by the runner. The engines reach the runner as its
  port, wired by `core/app/src/ports.rs`; nothing else asks an engine to write. *Source: product promises.*
  *Enforced: R1.3 (no feature and no window reaches an engine); a test of the runner; review of `core/app`.*
- **R5.2** The read-only check is made when the plan is about to run, against the connection as it is then, and again
  by the runner's guard for every step. *Source: [D14](decisions.md#d14--read-only-is-a-safeguard-of-datardo-not-a-permission).*
  *Enforced: tests named after each write card with the code `/read-only`; a test of the runner's guard.*
- **R5.3** A plan that cannot be undone says so in its confirmation, whatever the reason: the undo history is off, the
  write is over its limits, or the kind of write is never recorded. *Source: product promise.* *Enforced: a test of
  the runner for each reason.*
- **R5.4** The confirmation shows the steps that will be sent, and counts with the same filter or pattern the steps
  use. *Source: product promise.* *Enforced: a test of the runner.*
- **R5.5** MongoDB values keep their BSON type through every read, edit, copy, comparison, export, backup and restore:
  documents are read without promoting values and cross the bridge as canonical Extended JSON. Redis values keep their
  bytes, and cross as tagged bytes. *Source: product promise.* *Enforced: unit tests of `datardo-shared` and
  `datardo-engines` on every type; an integration test that takes one document of every type through each path.*
- **R5.6** The MCP server's tools never write, kill an operation or change a server setting, and those that return
  documents or values are offered only with `datardo.mcp.readData`; with it off no tool returns a value in a result,
  a count or the text of an error, and no tool reads a `system.*` collection the assistant names. *Source:
  [D16](decisions.md#d16--the-mcp-server-is-read-only-local-and-behind-a-token).* *Enforced: a test that lists the
  tools with the setting off, and one that runs every tool against a server whose user can only read.*

## R6 — Size and shape

- **R6.1** A function has at most 60 lines, 4 parameters and 3 levels of nesting; a React component at most 120
  lines. More parameters become a named struct or object; more nesting becomes a named function. *Source: Power of
  Ten, rule 4 (60 lines); project choice for the rest.* *Enforced on the TypeScript: ESLint
  (`max-lines-per-function`, `max-params`, `max-depth`). Review in the core, where Clippy's `too_many_arguments` fails
  only from 8 parameters.*
- **R6.2** A file has at most 400 lines; in Rust, the code before its `#[cfg(test)] mod tests`. *Source: project
  choice.* *Enforced on the TypeScript: ESLint (`max-lines`). Review in the core.*
- **R6.3** A module does the one thing its name says; there is no `utils`, `helpers` or `common`, except the helpers
  of the tests (`testing.rs`, `tests/common/`). *Source: project choice.* *Review.*
- **R6.4** Values that mean something have a type that says it (`ConnectionId`, `FeatureId`, `RefusalCode`), not a
  bare `String`; a parameter that switches behavior is an enum, not a `bool`; a `match` over an enum of the project
  names every case, and keeps `_` for values from outside. *Source: project choice.* *Enforced, partly: the compiler
  (a `match` covers every case); ESLint (`switch-exhaustiveness-check`) on the TypeScript; review.*
- **R6.5** Messages of the bridge are the types of `datardo_shared::bridge`, mirrored in `src/shared/bridge.ts`:
  enums tagged by `kind`, the same JSON on both sides. *Source: project choice.* *Enforced: the compiler and the type
  checker; the tests that compare the JSON the Rust writes with the JSON the TypeScript wrote.*

## R7 — Names

- **R7.1** Names are words, not abbreviations; types are nouns, functions verbs, predicates questions (`is_view`);
  no negated names. *Source: project choice.* *Review.*
- **R7.2** The words are those of the [glossary](glossary.md), with the name its **In code** column gives (in snake
  case for a Rust function or field), and never a word of its **Avoid** column, in the code as in the text of the
  interface. *Source: the ubiquitous language of Domain-Driven Design (Evans, 2003).* *Enforced for the documents:
  `catalog.py`; review for the code.*

## R8 — Comments and documentation

- **R8.1** Every public item has a doc comment that says what it is for, from the user's side when it is a feature.
  Comments say why, in full sentences; there is no commented-out code. *Source: project choice.* *Enforced, partly:
  rustc's `missing_docs`, an error under `-D warnings`; ESLint (`jsdoc/require-jsdoc` on exports); review.*
- **R8.2** A `TODO` names an open question of [decisions.md](decisions.md) or does not exist; `todo!()` does not exist.
  *Source: project choice.* *Enforced: `scripts/own-checks.mjs`, in `src` and `core`; Clippy's `todo`.*
- **R8.3** A change the user can see adds an entry under `## Unreleased` in `CHANGELOG.md`. *Source: Keep a
  Changelog.* *Review; the release job fails without the version's section.*
- **R8.4** Every setting the schema declares is a row of the [settings page](features/settings.md), with its default
  and the cards it changes, and every row is a declared setting. *Source: project choice.* *Enforced: `catalog.py
  --settings resources/settings.schema.json`.*

## R9 — The engines

- **R9.1** What the user types is parsed, never evaluated: mongosh syntax by `core/features/src/query/mongosh`, a
  Redis command line by `core/features/src/console`. Only a playground runs code, the user's own, in QuickJS in a
  process of its own. *Source: product promise.* *Enforced: R1.4 (only `datardo-playground` has a JavaScript engine);
  ESLint (`no-eval`, `no-implied-eval`, `no-new-func`) on the TypeScript; R14.3.*
- **R9.2** Every call to a server has a bound: a time limit, and for what returns many items a page size. The numbers
  are named constants, and the card names them. *Source: Power of Ten, rule 2 (bounded loops); project choice.*
  *Review; the cards' acceptance lines.*
- **R9.3** Redis keys are listed with `SCAN`, never `KEYS`; large values are read a page at a time. Only the console
  sends `KEYS`, when the user types it. *Source: Redis's documentation (`KEYS` blocks the server).* *Enforced: an
  integration test of `datardo-engines` that fails when the client sends `KEYS`.*
- **R9.4** The oldest servers are named constants (MongoDB 4.2, Redis 6.2). A feature that needs a newer server asks
  the engine what the server can do, and says so instead of failing. *Source:
  [D11](decisions.md#d11--the-official-drivers-and-the-oldest-servers-they-serve).* *Review; the cards' acceptance
  lines.*

## R10 — User interface

- **R10.1** The text of the interface is the cards', word for word, in sentence case, with `…` on an entry that asks
  something more. It lives in one module per area (`src/features/<area>/text.ts` for the window,
  `core/features/src/<area>/text.rs` for what the core says, copied word for word), not in the components. *Source:
  project choice.* *Review.*
- **R10.2** Colors, radii, spaces and font sizes come from the tokens; a style holds no literal color or size.
  *Source: project choice.* *Enforced: stylelint (`declaration-property-value-disallowed-list` for colors,
  `declaration-strict-value`).*
- **R10.3** Every control that starts a feature (a button, a menu entry, a link, a field that acts when changed)
  carries the identifier `area.action@place` of its card and of where it is, written whole in the code, never built
  from parts: `data-feature="document.delete@row-menu"`, or `"document.delete@row-menu"` in the Rust that names it.
  The card lists its places in **Entry points**. Tests find a control by its role and accessible name first, and by
  this identifier when the name repeats or changes. *Source: WCAG 2.2, 4.1.2 (Name, Role, Value); Testing Library's
  query priority; project choice for the form.* *Enforced: `catalog.py --sources src,core`.*
- **R10.4** Everything can be reached and done with the keyboard; focus is always visible; every control has a role
  and an accessible name. *Source: WCAG 2.2, 2.1.1, 2.4.7, 4.1.2.* *Enforced, partly: R10.5; the UI tests that use
  the keyboard only.*
- **R10.5** Every page and dialog passes an automated accessibility check in the UI tests, in the dark and in the
  light theme, against the rules of WCAG 2.2 levels A and AA that the tool covers; a rule disabled on purpose is named
  in the test with why. *Source: WCAG 2.2; axe-core's rule set.* *Enforced: the UI tests (`axe-core`, evaluated in
  the page) of `test/ui`, which drive the page against the real core through its test bridge
  ([D82](decisions.md#d82--the-windows-tests-drive-the-real-core-through-a-test-bridge-with-playwright)).*
- **R10.6** The window never waits: every call through the bridge is asynchronous (Tauri's `invoke`), and nothing that
  can take long runs in it; the core's commands never block the threads that answer them. *Source: product promise.*
  *Enforced: `invoke` has no synchronous form; review of the core.*
- **R10.7** A component draws what its View function returned and sends intents; it decides nothing about the
  product. *Source: the feature contract.* *Review.*
- **R10.8** A hover, a focus or a press changes colors, never where or how large anything is: a rule of a state
  (`:hover`, `:focus`, `:focus-visible`, `:focus-within`, `:active`, `[data-highlighted]`) sets no property of the
  layout (`display`, sizes, margins, paddings, borders' widths, `font-weight`, `gap`, positions, `transform`), and a
  control shown on hover keeps its place while hidden (`visibility` or `opacity`). A read in progress leaves what was
  shown in place until its answer comes, and says it is working only after 200 ms (`loadingSignDelayMs`, the token
  `--delay-busy`). *Source: WCAG 2.2, 3.2.1 (On Focus); project choice.* *Enforced: a stylelint rule of the repository
  (`datardo/state-keeps-layout`); the UI test `test/ui/polish/steady.spec.ts`, which hovers every control of the main
  pages and measures every word before and after.*
- **R10.9** The window works from 800 × 600 up: no island, control or text goes past its island or over another, a
  text cut short ends with `…` and says itself whole on hover, and a field of one line shows no scroll bar. *Source:
  project choice.* *Enforced: the UI test `test/ui/polish/fits.spec.ts`, at 800 × 600, 1024 × 700, 1440 × 900 and 1920
  × 1080, in both themes.*
- **R10.10** Text is at least 4.5:1 against every surface it is drawn on, and the border of a field (a box to type
  in, a list to pick from, a switch) and the focus at least 3:1, in both themes. A button is told by its text and needs
  no border of that contrast; the border of an island, which marks no control, is drawn but not held to a ratio.
  *Source: WCAG 2.2, 1.4.3 and 1.4.11.* *Enforced: `test/unit/theme/contrast.test.ts`, which reads the tokens and
  computes every pair.*
- **R10.11** Every control is a component of the kit in `src/ui/components` (the button, the icon button, the
  checkbox, the radio group, the switch, the field, the select, the segmented control, the menu button, the badge, the
  tooltip), drawn from the tokens; no file of `src/ui` outside `src/ui/components` renders a `<select>`, an
  `<input type="checkbox">` or an `<input type="radio">`, nor sets `appearance`. The browser's own controls take the
  look of the system and differ between the web views (in WebKitGTK a checkbox is drawn as an oval), and a module that
  styles its own buttons and fields drifts from the others. *Source: [D88](decisions.md#d88--controls-of-datardos-own-drawn-from-the-tokens).*
  *Enforced: `scripts/own-checks.mjs`.*

## R11 — Tests

- **R11.1** Every card has at least one test whose name holds its identifier: in Rust a test module named after the
  card in snake case, `mod document_delete`, in TypeScript `describe('document.delete', …)`. A test whose name starts
  with the identifier of an area names a card that exists. *Source: ISO/IEC/IEEE 29148 (verifiable, traceable
  requirements); project choice for the form.* *Enforced: `catalog.py --tests test,core`.*
- **R11.2** Each acceptance line of a card has a test: a feature's decisions as a unit test of its function, what
  reaches a server as an integration test against a real one, what is seen as a UI test. *Source: project choice.*
  *Review, at the end of each milestone.*
- **R11.3** `parse` functions are tested on replies recorded from real servers, kept in `test/fixtures` or the
  crate's `tests/fixtures`, including the awkward ones. *Source: project choice.* *Review.*
- **R11.4** No test mocks a driver: the engines are tested against real servers. The runner's ports may be faked,
  since they are the core's own. *Source:
  [D24](decisions.md#d24--tests-against-real-servers-and-the-built-application-driven-through-its-window).*
  *Review.*
- **R11.5** Tests are deterministic: the time and the seed are given (tokio's paused clock for timers), and no test
  depends on another. A fixed bug gets a test that failed before the fix. *Source: common practice.* *Review.*
- **R11.6** While the TypeScript of a module exists, its Rust port gives the same JSON on the same cases: its tests
  are ported with it, one Rust test per `it`, and what TypeScript computed is compared through fixtures that
  `scripts/fixtures/` writes from the TypeScript ([testing](testing.md#the-same-json-as-the-typescript)). *Source:
  [D77](decisions.md#d77--the-rust-application-is-built-beside-the-electron-one-then-replaces-it).* *Review.*

## R12 — Formatting and lints

- **R12.1** Rust of edition 2024. Every crate takes the workspace's lints (`[lints] workspace = true`):
  `unsafe_code = "forbid"`, `missing_docs`, all of Clippy's default groups, and `unwrap_used`, `expect_used`, `panic`,
  `todo` and `dbg_macro`; warnings are errors. No `unwrap`, `expect` or `panic!` outside tests: return a `Failure`, or
  prove with a pattern that it cannot happen. A lint allowed on purpose (`#[allow(…)]`) has a comment beside it that
  says why. *Source: the Rust API Guidelines; Clippy.* *Enforced: `cargo clippy --workspace --all-targets -- -D
  warnings`; `scripts/crate-layers.mjs` checks the lints of every crate.*
- **R12.2** The window's TypeScript has `strict`, `noUncheckedIndexedAccess`, `exactOptionalPropertyTypes`,
  `noImplicitOverride` and `noFallthroughCasesInSwitch`; no `any`, no non-null assertion without a comment that says
  why; ESLint with typescript-eslint's strict type-checked rules, warnings as errors. *Source: the TypeScript
  handbook; typescript-eslint.* *Enforced: `tsc`; `npm run lint`.*
- **R12.3** rustfmt formats the Rust (`rustfmt.toml`: 120 columns, `use_small_heuristics = "Max"`); Prettier formats
  everything else: 120 columns, single quotes, semicolons, trailing commas. *Source: project choice.* *Enforced:
  `cargo fmt --all --check`; `prettier --check`.*
- **R12.4** Files are UTF-8 with LF line endings. *Source: project choice.* *Enforced: `.gitattributes`,
  `.editorconfig`, rustfmt, Prettier.*

## R13 — Changes and commits

- **R13.1** One commit per piece of work, with its card, its tests and its changelog entry. The message is one
  imperative sentence on what changes for the user, with no prefix. *Source: project choice.* *Review.*
- **R13.2** A commit passes `npm run check`, the checks of the Rust core included. *Source: project choice.*
  *Enforced: the CI on every pull request.*
- **R13.3** Committing and pushing to `origin` are done when asked, never with `--force`; publishing a release is the
  author's. *Source: project choice.* *Review.*

## R14 — Secrets and untrusted input

Each rule answers a threat of [security.md](security.md).

- **R14.1** Connection strings, passwords, keys, passphrases and the MCP access token are kept only in the secret
  storage: never in settings, the connections file, the Log, a plan's steps as shown, a crash report or a file
  written without the user asking for passwords. *Answers T1.* *Enforced: a test that saves a connection and searches
  every file of the data folder and the Log for its password.*
- **R14.2** When the system has no keychain, secrets stay in memory and nothing is written in clear text. *Answers
  T2.* *Enforced: a test of `datardo-storage` with no keychain.*
- **R14.3** No secret crosses the bridge to the window: a form receives an empty field, and an empty field means "keep
  the saved one". *Answers T3.* *Enforced: a test of the bridge's messages for the connection form.* One exception,
  and no other: the password of a server user that is being created or changed is typed or generated in its dialog,
  crosses the bridge once in each direction, is shown once with **Copy password**, and is kept nowhere after
  (`user.create`, `user.change-password`; T21;
  [D41](decisions.md#d41--a-new-users-password-passes-through-the-window-once)). *Enforced: a test that the state of
  the window holds no password once the dialog and its notification are closed, and that the Log and the steps
  shown hold `***`.*
- **R14.4** Text and files from outside (deployments' data, imports, connection files, backups, saved query files)
  are parsed with limits on size and depth, and never run. *Answers T5.* *Enforced: R9.1; tests with oversized and
  malformed files.*
- **R14.5** The window shows values from outside as text. No component sets HTML from a value. *Answers T7.*
  *Enforced: ESLint (`react/no-danger`).*
- **R14.6** The window is a page of the system's web view that can ask Tauri nothing but what its capability grants
  (`core/app/capabilities/default.json`: the core's events and moving the window) and the bridge's commands; it has a
  Content Security Policy (`tauri.conf.json`) that allows only the application's own files and the bridge, cannot
  navigate or open windows, and a link opens in the system's browser only when it is `https`. Only while Datardo runs
  from the sources on Vite's development server (`npm run dev`, never in a packaged Datardo), the policy (`devCsp`)
  also lets the page run the inline script that server writes into it and reach its socket: without them the page
  does not start. *Answers T7.* *Enforced for the Electron application: `test/unit/window/content-policy.test.ts`.
  Review for the Tauri application, until a test reads its policy and its capability.*
- **R14.7** The MCP server listens only on `127.0.0.1` and refuses a request without the token, from another host or
  from another origin, or with a body over 1 MB, and answers at most 20 messages of a JSON-RPC batch. *Answers T8.*
  *Enforced: integration tests of the HTTP server.*
- **R14.8** An SSH server's key is confirmed by the user the first time and checked every time after. *Answers T4.*
  *Enforced: an integration test with a changed key.*
- **R14.9** Datardo makes no network call the user did not cause or a setting did not allow. The only call it makes
  by itself is the check for a newer version, which `datardo.window.checkForUpdates` turns off
  (`window.check-update`,
  [D44](decisions.md#d44--datardo-says-when-a-newer-version-exists-and-installs-nothing-by-itself)), through
  `reqwest` ([D83](decisions.md#d83--the-check-for-a-newer-version-uses-reqwest)). *Answers T15.* *Enforced: a UI test
  that counts the requests of a start: one with the setting on, none with it off; review for the rest.*
- **R14.10** The core opens a file with the system's program only when a step of this session wrote it and its type
  is one that programs open as data; otherwise it shows the file in its folder. A path the window sends is never
  opened as it is. *Answers T24.* *Enforced: unit tests of the actions that open a path.*
- **R14.11** On macOS and Linux the files of the data folder and the temporary copies of GridFS files are readable
  only by the user (`0600`, folders `0700`), also those an older version made. *Answers T20, T25.* *Enforced: tests
  of `datardo-storage` and of `gridfs.open` on Linux.*
- **R14.12** The packaged Electron application has the fuses of [platform](platform.md#the-packaged-application). The
  Tauri application has no Node to turn on and carries the page's files inside its binary. *Answers T23.* *Enforced: a
  test of the packaged Electron application in the CI that reads its fuses.*

## R15 — Stored data

Each rule serves [data.md](data.md).

- **R15.1** Every file Datardo writes for itself carries a `version`. *Source:
  [D21](decisions.md#d21--every-stored-format-carries-a-version-from-the-first-release).* *Enforced: a test that
  reads every file `datardo-storage` writes.*
- **R15.2** An older version is migrated by a function with a test that reads a recorded old file; a change to a
  format adds its migration and its recorded file in the same commit. *Source: D21.* *Enforced: the migration
  tests; review.*
- **R15.3** A file of a newer version is never overwritten; a damaged file is kept aside under another name, the user
  is told, and nothing else is deleted because of it. *Source: D21.* *Enforced: tests of `datardo-storage` with a
  newer and a damaged file of each kind.*
- **R15.4** Files are written atomically: beside, then renamed, by the store of `datardo-storage`. *Source: project
  choice.* *Enforced, partly: the tests of the store; review of the other crates.*
- **R15.5** The names of settings, of stored files and of their fields are not renamed without code that reads the
  old name. *Source: product promise.* *Review.*

## What the checks enforce

`npm run check` runs these in order, the TypeScript's first and then those of the Rust core
(`scripts/check-rust.mjs`, also `npm run check:rust`); the CI runs it on Windows, macOS and Linux.

| Check | Rules |
| --- | --- |
| `tsc --noEmit` | R6.5, R12.2 |
| ESLint | R1.5, R3.1, R4.6, R6.1, R6.2, R6.4 partly, R8.1 partly, R9.1, R12.2, R14.5, for the TypeScript |
| stylelint | R10.2, R10.8 (`datardo/state-keeps-layout`) |
| Prettier | R12.3, R12.4 |
| dependency-cruiser | R1.3, R1.4, R2.5, for the TypeScript |
| license-checker | R1.2, for the packages |
| `scripts/own-checks.mjs` | R1.1 for the packages, R2.1, R8.2, R10.11 |
| `python scripts/check_catalog.py docs` (catalog.py with `--sources`, `--tests`, `--commands`, `--settings`, for the cards built) | R2.3, R4.2, R7.2 for the documents, R8.4, R10.3, R11.1 |
| Unit tests of the TypeScript (`npm test`) | R10.10, and the acceptance lines of the cards while the TypeScript holds them |
| `cargo fmt --all --check` | R12.3, R12.4 |
| `scripts/crate-layers.mjs` (from `cargo metadata`) | R1.1 for the crates, R1.3, R1.4, R1.5 for what is linked, R2.2, R3.1 partly, R9.1 partly, R12.1 for the lints of every crate |
| `cargo deny check licenses` (`deny.toml`) | R1.2, for the crates |
| `cargo clippy --workspace --all-targets -- -D warnings` (with `core/shared/clippy.toml` and `core/features/clippy.toml`) | R1.5, R3.1, R4.6 partly, R8.1, R8.2, R12.1 |
| Unit tests of the crates (`npm run test:rust`, and the tests of `datardo-shared`) | R4.3 to R4.5, R5.2 to R5.5, R14.1 to R14.3, R14.10, R15.1 to R15.3, and the acceptance lines of the cards |
| Integration tests (`npm run test:rust:integration`; `npm run test:integration` for the window's matcher) | R5.5, R5.6, R9.3, R14.7, R14.8, R14.11, and the acceptance lines that reach a server |
| UI tests (`test/ui`, `npm run test:ui`, through the test bridge: D82) | R10.4 partly, R10.5, R10.8 (`test/ui/polish/steady.spec.ts`), R10.9 (`test/ui/polish/fits.spec.ts`), R14.6, and the acceptance lines that are seen |

The checks start in the first milestone; a rule's check is listed in the [roadmap](roadmap.md) under the milestone
that turns it on.
