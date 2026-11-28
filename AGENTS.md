# Working on Datardo

Datardo is a desktop client for MongoDB and Redis (a core in Rust on Tauri 2, a window in TypeScript and React), a
rewrite of Mongoster with a window of its own and Redis added. The product is described in
[docs/product.md](docs/product.md); the documents are listed in [docs/README.md](docs/README.md). The Rust core
replaced the Electron application and its TypeScript core, which are deleted (D77); what the window calls while it
draws stays TypeScript (D76).

## Ground rules

- **Every feature is a function with a card.** Read the [feature contract](docs/feature-contract.md) before writing
  one. A feature returns a question, a read, a refusal or a plan; only the runner changes anything. A change the user
  can see changes its card, its tests and `CHANGELOG.md` in the same commit; a new feature has its card first.
- **The code rules are numbered** in [docs/code-rules.md](docs/code-rules.md) and most are checked by `npm run
  check`. A change that needs to break one changes that page first, in its own commit, with the reason.
- **Layers**: the crates `datardo-shared` and `datardo-features` are pure; drivers only in `datardo-engines`; Tauri
  only in `core/app`; the runner reaches engines and storage only through its ports; React only in `src/ui`; the window
  never reaches the core except through the bridge ([architecture](docs/architecture.md#who-may-use-whom)).
- **Dependencies** are the crates of decision D79 in `Cargo.toml` of the workspace, and in the window the packages of
  D22. Adding one is a decision, written in [docs/decisions.md](docs/decisions.md) in the same commit.
- **Mongoster may be read and ported.** It is the same author's (version 0.8.0, then 0.9.0 and 0.10.0, which M37 to M42
  bring; ask for the path of its checkout).
  Cards say where it does the same thing (**Ported from**). Port behavior and pure code, reshaped to these rules;
  never its host classes, its `vscode` calls or its plain-DOM views.
- **The words are the glossary's** ([docs/glossary.md](docs/glossary.md)), in the code as in the text of the
  interface; never a word of its **Avoid** column.
- **The promises** of [docs/product.md](docs/product.md#what-stays-the-same) hold for every feature: read-only means
  no writes, a dangerous write is shown before it runs, types and bytes survive, secrets stay in the secret storage.
- **Secrets are never logged**, never sent to the window, never written in clear text.
- **A change to a stored file** adds its migration and a recorded old file in the same commit
  ([docs/data.md](docs/data.md)).
- **Identifiers are written whole**: `data-feature="document.delete@row-menu"`, `refuse("document.delete/read-only",
  …)`, `OperationFeature { id: "document.delete", … }`, `command("document.delete", …)`, the test module
  `mod document_delete`. Never build one from parts: the checks and a search must find it.
- **English** in the repository: code, comments, documents, text of the interface.
- **Commit and push only when asked**, one commit per piece of work, with a message that is one imperative sentence on
  what changes for the user. A push goes to `origin`, never with `--force`; publishing a release stays the author's.
- **Decisions are not edited away.** A decision that changes is replaced by a new one; an idea that changes several
  areas, a decision, a dependency or a stored format is proposed to the author before it is built.

## Commands

```bash
npm ci                     # install exactly what the lockfile says
npm run tauri:dev          # start Datardo from the sources on Tauri, with its data in ./.data (npm run dev too)
npm run window:dev         # the window alone, served by Vite on port 5173 (tauri:dev starts it)
npm run check              # the TypeScript's checks and unit tests, the catalog, then npm run check:rust
npm run check:rust         # rustfmt, the crates' layers, cargo deny, clippy, the crates' unit tests
npm run test:rust          # the crates' unit tests only (cargo test --workspace --lib --bins)
npm run test:rust:integration   # every test of the crates, against real MongoDB and Redis servers
npm test                   # the window's unit tests only
npm run test:integration   # the window's matcher (table.match) against a real MongoDB
npm run test:ui            # the window's UI tests in Playwright's WebKit and Chromium, against the real core (D82)
npm run tauri:build        # the installer of the Tauri application for this system
python scripts/catalog.py docs            # check the catalog alone
python scripts/roadmap.py docs            # write docs/roadmap.md again after adding, renaming or moving a card
python scripts/catalog.py docs --index    # then write docs/features/README.md again
```

The window's UI tests (`test/ui`) build `datardo` with the feature `test-bridge` and the page once, then start a core
per test behind its test bridge (`DATARDO_UI_NO_BUILD=1` skips the builds; the browsers come from `npx playwright
install webkit chromium`): [docs/testing.md](docs/testing.md#the-windows-tests-through-the-test-bridge). `python
scripts/check_catalog.py docs` is the catalog check that `npm run check` runs: catalog.py with the checks of the
sources (`src` and `core`), the tests (`test` and `core`), the commands and the settings, for the cards the index marks
*Built*. Cargo builds in `CARGO_TARGET_DIR` when it is set; on a mounted Windows disk, set it to a folder of the Linux
disk. `npm run check:rust` needs `cargo deny` (`cargo install cargo-deny --locked`). The integration tests need a
MongoDB, and those of the crates a Redis too: [docs/testing.md](docs/testing.md) says how they are found
(`MONGOMS_SYSTEM_BINARY`, `DATARDO_TEST_REDIS_BINARY` or `DATARDO_TEST_REDIS_URL`).

## Where to start

1. Read [docs/README.md](docs/README.md), then the product, the feature contract, the architecture and the code
   rules.
2. Open the milestone in progress in [docs/roadmap.md](docs/roadmap.md). Read its section and every card it lists.
3. Build its **Features** in order, one card at a time: the Rust function, the tests of its acceptance lines (in a
   module named after the card), then the view when it has one. Then its **Beyond the cards**.
4. Tick its exit criteria, mark its cards *Built* in [docs/features/README.md](docs/features/README.md), and set the
   milestone's status.
5. Build nothing outside the milestone without asking. A question the documents do not answer becomes an open
   question in [docs/decisions.md](docs/decisions.md), with the card it concerns, before the code guesses.
