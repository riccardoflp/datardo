# Decisions

The choices that shape Datardo, each with why, what was rejected and what it costs. A decision is never edited away:
when it changes, a new one replaces it and the old one says *Replaced by*. A decision marked *to confirm* was taken
while writing these documents and waits for the author's word; one the author confirmed says so, with the date. The
open questions are at the end.

## D1 — A desktop application of its own, on Electron

Datardo is one desktop application for Windows, macOS and Linux, built on Electron. It is not a VS Code extension and
does not imitate one. Electron is what Mongoster's desktop app already runs on, so Mongoster's core (the driver code,
mongosh syntax, the undo history, backups, the MCP server) is ported instead of rewritten, and the window is drawn by
the same browser engine on the three systems. Rejected: Tauri 2 with a Rust core (an installer of 10 to 15 MB and less
memory, but nothing of Mongoster reused, two to three times the work, and three different system web views to test);
Tauri 2 with the core in a Node process beside it (two runtimes to package and update for a small gain); a native Rust
interface with egui, as Gitardo Desktop (the lightest, but tables, editors with autocomplete, charts and diagrams would
be written by hand). The cost: an installer of about 100 MB, and more memory than a native program.
*Replaced by [D75](#d75--tauri-2-with-a-core-in-rust-the-window-stays-react); the Electron application follows it until the switch of
[D77](#d77--the-rust-application-is-built-beside-the-electron-one-then-replaces-it).*

## D2 — TypeScript everywhere; Mongoster is ported, not rewritten in a clean room

Every part is TypeScript. Mongoster 0.8.0 belongs to the same author: whoever builds a feature may read its code, and
the cards name where Mongoster does the same thing (**Ported from**). What is ported is behavior and the pure code
that already has the right shape (parsing and formatting values, the archive format, schedules, comparisons). The
design is not ported: Mongoster's host classes mix decisions with VS Code calls, and Datardo's features are functions
([D9](#d9--every-feature-is-a-function-and-the-runner-carries-it-out)). The cost: a ported file must be reshaped to
the rules of this repository before it is committed, not pasted.
*Its first sentence is replaced by [D75](#d75--tauri-2-with-a-core-in-rust-the-window-stays-react): the core is Rust, the window stays TypeScript. Mongoster may still
be read, and its behavior is ported.*

## D3 — React for the window, styles from tokens, no component library

The window is written with React and TypeScript. It has the widest set of well-tested pieces for what Datardo needs
(lists of a million rows drawn a screen at a time, accessible menus and dialogs, the editor's bindings). Styles are
plain CSS: one file of tokens (colors, radii, spaces, font sizes) and one CSS module per component; themes and the
color of a connection are a change of tokens. Menus, dialogs, popovers and tooltips are built on headless accessible
primitives (Radix Primitives), which bring behavior and no look. Rejected: Svelte 5 and SolidJS (less code or finer
updates, but more components to write by hand); no framework, as Mongoster's webviews (its largest views are files of
two thousand lines); Tailwind (a build dependency and noisier markup for no gain here); a component library with its
own look (the islands would be styled against it). This replaces Mongoster's choice of plain DOM, whose reason was
never recorded.

## D4 — CodeMirror 6 wherever code is typed

Filters, sorts, projections, pipelines, documents, playgrounds and the Redis console all use one editor, CodeMirror 6,
with Datardo's own highlighting and autocomplete for mongosh syntax and for Redis commands. It is light, many small
instances cost little, and its look comes from the tokens. Rejected: Monaco, which Mongoster's desktop app uses (about
5 MB, made for one large editor, awkward in a one-line field and rigid to theme); both (two editors, two themes and two
autocompletes to keep alike).

## D5 — The window draws its own frame

There is no title bar of the operating system. The top bar is part of the window and drags it. On Windows the
system's own minimize, maximize and close buttons are drawn over the top bar's right end, so that snap layouts and
the system's behavior are kept; on macOS the traffic lights are inset at its left and the system's menu bar stays; on
Linux Datardo draws its three buttons. On Windows and Linux there is no menu bar: everything is in the window and in
Go to. The cost: per-platform code for the frame, and keyboard access to what a menu bar would have given, which Go to
provides.

## D6 — Islands, a rail outside them, one connection at a time

The layout is the sketch called A1: the top bar, the rail and the status line sit on the window's background; the
connection island, the tree island, the main island and the inspector island float on it. The explorer shows one
connection, the current one, and follows the active tab; every connection is on Home and in the connection switcher;
the tabs of all connections stay in the tab strip, grouped and colored by connection. Rejected, from the sketches: one
tree of every connection, as Mongoster (it grows without bound and mixes engines); a single focused column; tiled
panes; one space per connection with a dashboard; columns that open to the right; a notebook of cells; and projects
with environments, of which only **Open on another connection** was kept. The main island is one: no split in the
first release ([Q7](#open-questions)).

## D7 — Home is the first page

Datardo opens on Home: the places used last, and every connection as a card. With the explorer showing one connection
at a time, something must show them all, and the first run needs a place that says what to do. Rejected: opening on
the last tab only (nothing to show the first time), and a tree of every connection (D6).

*Confirmed by the author on 2026-11-18, with this precision, which answers Q1*: Home is what Datardo opens on at the
first start, when there is no tab to restore, and when `datardo.tab.restore` is off. When tabs are restored, they come
back as they were and the one that was active is active again (`tab.restore`); Home is one `Ctrl+K` or one click on
the rail away.

## D8 — Engines behind one interface; MongoDB and Redis first

An engine is a module of the main process that connects, tests, runs a request and runs a step for one kind of
database, and says what the connected server can do. Everything that is not about one engine is written once: the
window, connections with folders, colors, read-only, TLS and SSH tunnels, the runner, the undo history, the Log,
scheduled tasks, the MCP server, settings. The areas of the catalog belong to the app or to one engine. Another engine
later is a new module and new areas, with no change to the others. Rejected: one product per engine; a common query
language over the engines ([D10](#d10--the-user-reads-and-writes-the-engines-own-language)).

## D9 — Every feature is a function, and the runner carries it out

A feature is one pure function that returns what it needs next: a question, a read, a refusal with a code, or a plan
of steps. The runner asks, reads, refuses, confirms, records the undo, runs the steps, logs and publishes
([feature contract](feature-contract.md)). Features are tested without a window, a server or a disk, a write is shown
before it runs exactly as it will be sent, and the Log names the feature of every step. This is the target Mongoster's
documents proposed for its new code (its open question Q1), adopted here from the first line. The cost: a feature
cannot simply call the driver, and what it needs to know must be named as a read.

## D10 — The user reads and writes the engine's own language

For MongoDB, filters, documents, pipelines and values are mongosh syntax (`ObjectId("…")`, `ISODate("…")`, `/re/i`),
parsed by Datardo and never evaluated; it is what MongoDB users know, and it keeps the BSON types that JSON loses. For
Redis, commands are written as in `redis-cli`, and values are text, JSON or bytes in hexadecimal. Datardo does not
invent a language over them.

## D11 — The official drivers, and the oldest servers they serve

MongoDB through the `mongodb` package, 4.2 or later; Redis through the `redis` package (node-redis), 6.2 or later
(`COPY`, `SCAN … TYPE`, ACL users, RESP3); SSH tunnels through `ssh2`. An older server is refused when connecting, with
its version in the message. Rejected: `ioredis` (as capable, but node-redis is the client Redis itself maintains and
documents first); Mongoster's own small RESP client (enough to publish events, not for a Redis client).

## D12 — Redis in the first release: one server

A Redis connection reaches a standalone server or one replica, with a password or an ACL user, TLS and an SSH tunnel.
Redis Cluster and Sentinel are not in the first release: a server in cluster mode is refused when connecting. Keys of a
module's type (RedisJSON, time series, search) are listed and can be renamed, expired and deleted, but their values
are not shown. The cost: no use against a cluster until that work is done ([Q6](#open-questions)).

## D13 — An undo history of Datardo's own, for documents and for keys

Neither engine has an undo. Before a write to documents, Datardo saves the documents as they were; before a write to
keys, each key as `DUMP` returns it, with its expiry. They are kept in compressed files in the data folder, with
limits on size, age and count (`datardo.undo.*`, Mongoster's defaults). Undoing writes them back and is itself
recorded. The cost: disk space, a second read before every write, and writes over the limits that cannot be undone,
which the confirmation says.

## D14 — Read-only is a safeguard of Datardo, not a permission

A connection marked read-only makes Datardo refuse every write through it; the server's user is not changed or
checked. It protects against a mistake on a production connection, not against someone who means harm. The check is
made when a write is about to run, not when a tab was opened, so that a connection made read-only stops the tabs that
were already open.

## D15 — A dangerous write shows its plan; what is lost for good is confirmed by typing its name

A plan whose danger is *Confirm* is shown in a confirmation with its steps as they will be sent, how much they touch
and whether they can be undone, and one button named after the action. A plan whose danger is *Destructive* asks the
user to type the name of what is lost: a collection, a database, a pattern of keys. The same holds wherever the plan
comes from, so dropping a collection through a structure comparison asks what dropping it from the tree asks (this
settles Mongoster's open question Q11).

## D16 — The MCP server is read-only, local and behind a token

The MCP server listens on `127.0.0.1` only, needs a bearer token kept in the secret storage, has no tool that writes,
kills an operation or changes a server setting, and gives documents and values to the AI only with
`datardo.mcp.readData`. It is off until the user turns it on. Its default port is 37018, so that Mongoster's server on
37017 can run beside it. The tools for MongoDB keep Mongoster's names; the tools for Redis start with `redis_`, and
none runs a command the assistant writes.

## D17 — redis-oplog through a linked Redis connection

Meteor apps using `cultofcoders:redis-oplog` see only the writes announced on Redis. A MongoDB connection can be linked
to a saved Redis connection, and Datardo then publishes its writes to documents there, as the package does. A Redis
error does not stop the write. The link takes the place of Mongoster's Redis URL kept per connection: the Redis server
is a connection like any other, shown under the MongoDB one, and its Pub/Sub page shows the events arriving.

## D18 — Backups in mongodump's formats, written by Datardo

Backups and restores read and write the formats of `mongodump` and `mongorestore` (folders of `.bson` and
`.metadata.json`, and the archive format, gzipped or not) with Datardo's own code, ported from Mongoster, not by
running the MongoDB Database Tools. Backups move both ways between Datardo and the tools, and nothing needs to be
installed. The cost: what the tools do and Datardo does not is left out and said.

## D19 — Scheduled tasks run inside Datardo, which is one instance

Scheduled backups and exports run while Datardo is open, in its window or in the tray; nothing is installed in the
operating system's scheduler. Datardo runs as one instance with one window: starting it again brings the window to the
front. The files of the data folder then have one writer, and Mongoster's lock between windows has no place. The cost:
no run while Datardo is closed (missed runs can run at the next start), and no second window.

## D20 — Datardo keeps its own data and starts empty

Datardo's data folder is its own. It does not read Mongoster's storage, in VS Code or in its desktop app. Connections
come over by exporting them from Mongoster and importing the file, which Datardo reads as Mongoster wrote it; saved
queries *in the folder* use Mongoster's file format, so one folder serves both. Rejected: reading Mongoster's storage
at the first start (its secrets are held by VS Code's keychain entry, and its formats carry no version).

## D21 — Every stored format carries a version from the first release

Each file Datardo writes for itself has a `version`. An older one is migrated by a function with a test that reads a
recorded old file; a newer one is never overwritten; a damaged one is kept aside under another name, the user is told,
and nothing else is deleted because of it. This answers the two ways Mongoster can lose its undo history and its
scheduled tasks to one unreadable file.

## D22 — Dependencies from a list, with their licenses checked

What runs in the product is what `package.json` lists and nothing else, bundled into the application. Adding a
dependency is a decision recorded here. Every dependency, direct or not, has a license of the allowed list (MIT, ISC,
BSD-2-Clause, BSD-3-Clause, Apache-2.0, 0BSD, BlueOak-1.0.0, CC0-1.0, and CC-BY-4.0 for the icons; the Unlicense
since [D47](#d47--the-unlicense-joins-the-allowed-licenses)), comes from the npm registry, and is pinned by the
lockfile; the notices of what is bundled are written into the installer. The list at the start: `mongodb`, `redis`, `ssh2`, `json5`, `acorn`, `chart.js`, `react`, `react-dom`, Radix Primitives, the
CodeMirror 6 packages, `@tanstack/react-virtual`, `@vscode/codicons`.
*Its list is replaced by [D79](#d79--the-crates-of-the-core) for the Rust application; its rule stays.*

## D23 — Codicons for every icon

The icons are Codicons (`@vscode/codicons`), the set Gitardo Desktop uses, so the sibling applications look alike. They
are licensed CC BY 4.0: the About page and the notices credit them.

## D24 — Tests against real servers, and the built application driven through its window

Unit tests (Vitest) for every feature, since features are pure. Integration tests against a real `mongod` (a standalone
and a single-node replica set, started by `mongodb-memory-server`) and a real Redis server, with no mock of a driver.
Tests of the window drive the built application with Playwright, find controls by role and name and by their
`data-feature`, and run axe-core on every page. The cost: a Redis server must be found on the machine that runs the
integration tests ([testing](testing.md#throwaway-servers)).

## D25 — Windows first, then macOS and Linux

The three systems are built and tested by the CI from the first milestone, so that nothing is written for one only.
A milestone is done when its exit criteria pass on Windows; macOS and Linux are brought to the same criteria in the
milestone before the first release.

## D26 — Secrets are encrypted with a key of the system's keychain, or not kept

The secret storage is a file encrypted with Electron's `safeStorage` (DPAPI on Windows, Keychain on macOS, the secret
service on Linux). When the system offers no keychain, Datardo says so and keeps secrets in memory until it quits; it
never writes them in clear text. No secret is sent to the window process: a form shows an empty field, and an empty
field means "keep the saved one".

## D27 — The window process is a sandbox

The window process has no access to Node, to the disk or to the network. It talks to the main process through one
typed bridge, shows values from deployments as text, loads nothing from the network, and cannot navigate away. A value
in a database can therefore not run code or make Datardo write.

## D28 — These documents, and the rules they chose

The documents follow the layout of the project-spec skill, in English: product, architecture, code rules, feature
contract, platform, testing, roadmap, decisions, glossary, security, stored data, quality, risks, and the catalog of
features with one card per feature. The rules that cost work on every change were all chosen: controls carry the
identifier of their feature, every command has a card, every card has a test named after it, refusals have codes, the
Log names the feature, the settings declared are the settings documented, accessibility is checked by a test, and the
licenses of dependencies are checked. There is no `SECURITY.md` until the private channel for reports is named
([Q5](#open-questions)). *This last sentence is replaced by
[D46](#d46--a-public-repository-the-mit-license-reports-through-github), which names the channel.*

## D29 — Saved queries for me, or in the queries folder of a connection

A saved query is kept *for me*, in the data folder, or *in the folder*: a JSON file of the queries folder the user
gave the connection, one file per query, in Mongoster's format and layout, with nothing secret in it, so that a team
shares the folder through git. Datardo has no workspace, so the folder belongs to the connection.

## D30 — Numbers that are Datardo's own

Limits, defaults and timeouts are Mongoster's where it has them. The numbers Mongoster never had are chosen by Datardo
and marked *(Datardo's choice)* on their cards; they are listed together in
[features/settings.md](features/settings.md#numbers-that-are-datardos-own) so that they can be reviewed at once.

## D31 — A step says what happens when it fails

A plan stops at the first step that fails, unless that step says otherwise: *go on*, or *instead* with other steps for
the errors it names; and steps may be in groups, where a failure stops its group only. The confirmation shows all of
it. Needed by cards that Mongoster runs this way: `index.edit` (the old index is created again when the new definition
is refused), `monitor.clear-profiler`, `monitor.set-collection-balancing`, `structure.apply` (a failed step stops its
own difference), `gridfs.upload` (one file at a time). Rejected: the runner always stopping (these features would lose
their recovery), and features catching errors themselves (a feature decides, it does not run).
*Confirmed by the author on 2026-11-18.*

## D32 — Types are kept apart in the table and in what is copied

A value keeps its BSON type from the driver to the cell and back: the window holds canonical Extended JSON,
`query.format` writes `Double(5)` and `NumberLong(5)` where a plain `5` would read back as Int32, and `query.parse`
reads every constructor it writes. A document copied from the table and pasted into the insert dialog is inserted with
its types. Mongoster's table holds relaxed Extended JSON and loses them; that is its known weakness, not ported.
Rejected: keeping Mongoster's behavior for the sake of shorter text in a copy. *Confirmed by the author on 2026-11-18.*

## D33 — Closing and quitting ask about unsaved changes; drafts are for crashes

A document tab or a playground tab with unsaved changes asks before it closes, and quitting asks once for all of them
(`tab.close`, `window.quit`). The unsaved text is also kept aside as a draft, which comes back only when Datardo did
not close by itself: a crash, a kill, a forced shutdown (`tab.restore`, `window.recover`). Rejected: never asking and
always restoring (a restored edit of a document may be stale by the time it is saved).
*Confirmed by the author on 2026-11-18.*

## D34 — Removing a connection removes what Datardo keeps about it

`connection.remove` deletes the connection's secrets, its remembered state (recent queries, columns' layouts, the
console's history, playground targets), its queries saved for me, its pins and its operations of the undo history, and
its confirmation says so. Files in the user's places stay: the queries folder, backups, exports. Scheduled tasks stay
and say the connection was removed. Mongoster leaves the state behind. For a collection: a rename carries its state
along, a drop leaves it. *Confirmed by the author on 2026-11-18.*

## D35 — One line on undo, and one more question when it turns out too large

Every confirmation of a write carries the line `undo.note` gives. When what must be kept turns out over a limit while
it is read, `undo.record` asks whether to go on without the possibility to undo, before anything is written (for a
plan in batches, before the batch that passes the limit). So the user never learns after the fact that a write was not
recorded. This is Mongoster's behavior for Update many and Delete many, made the rule for every write.

## D36 — What is destructive

A plan is *destructive* (the user types a name) when it loses, beyond the undo history, something that has a name:
a database, a collection, a bucket, an index, every key matching a pattern, the destination of a copy or a restore
that drops first, the collections a structure comparison drops. Mongoster asks for several of these with one button
(`index.drop`, `index.drop-search`, `gridfs.drop-bucket`, `transfer.copy-collection`, `backup.restore`,
`structure.apply`). Writes to documents that cannot be undone only because of their size stay *confirm*, with the
line that says so. *Confirmed by the author on 2026-11-18. Its last sentence is replaced, for a write with an empty
filter, by [D39](#d39--an-empty-filter-that-cannot-be-undone-asks-for-the-collections-name).*

## D37 — Keys are exported as Redis commands

`key.export` writes a text file of Redis commands (`SET`, `HSET`, `RPUSH`, `SADD`, `ZADD`, `XADD`, `PEXPIREAT`,
and `RESTORE` for what has no command), with the extension `.redis`, which `redis-cli` can also run. It keeps the bytes
and the expiry of every key; it does not keep a stream's consumer groups. Rejected: JSON Lines (no other tool reads
it) and dumps only (tied to the server's version). *Confirmed by the author on 2026-11-18.*

## D38 — What the Redis console confirms, and what read-only refuses there

The console runs ordinary writes at once (`DEL`, `SET`): it is where the user types commands on purpose, and they are
not recorded in the undo history, which the tab says. It confirms what loses data wholesale or changes the server
(`FLUSHDB`, `FLUSHALL`, `SHUTDOWN`, `CONFIG SET`, `KEYS` on a large database), the worst by typing. On a read-only
connection it refuses every command the server flags as a write, those that change the server or other clients
without writing a key (`PUBLISH`, `CONFIG SET`, `CLIENT KILL`, `SCRIPT FLUSH`, every script), and any command it
cannot classify (`console.classify`). Datardo's own publishing for redis-oplog through a linked connection is not a
command of the user and is not stopped by that connection being read-only (`oplog.publish`).
*Confirmed by the author on 2026-11-18.*

## D39 — An empty filter that cannot be undone asks for the collection's name

A write to documents is *destructive*, and the collection's name is typed, when both hold: its filter is empty, so it
takes every document of the collection, and it will not be recorded in the undo history, because the undo history is
off in the settings or for the connection, or because what must be kept is over a limit. It concerns Update many,
Delete many and the column actions (`document.update-many`, `document.delete-many`, `field.rename`, `field.remove`,
`field.convert-type`). The cards decide it from what `undo.note` says before the confirmation; when the write was to
be recorded and turns out too large while it is read, the question of `undo.record` asks for the name in the same
way. A filter is empty when, parsed, it is `{}`: the rule reads the filter as written in the query bar, not what it
matches; a column action adds its condition on the field to it, and still reaches every document that has the field.
A pipeline
that ends with `$out` onto a collection that exists replaces it whole, and asks for that collection's name
(`aggregate.write-output`); `$merge` stays *confirm*. Every other case stays as
[D36](#d36--what-is-destructive) left it: an empty filter that will be recorded is *confirm*, and so is a filter that
is not empty, with the line that says it cannot be undone. Mongoster asks for all of these with one button. Rejected:
typing the name for every empty filter (the undo history already gives the documents back), and for every write that
cannot be undone (a filter that names its documents is a choice already made).
*Decided by the author on 2026-11-18; answers Q12.*

## D40 — The playground asks before it drops

A playground runs what its script says, and Datardo neither confirms its writes nor records them in the undo history:
the tab says so. One exception: when the script calls `dropDatabase()` or the `drop()` of a collection, also through
`runCommand` or on a database reached with `getSiblingDB`, the run waits at that call and the user types the name of
what is dropped, as for any destructive plan. Cancelled, the call is not sent and throws in the script. Every call is
asked about by itself. So the promise that what is lost for good is shown before it runs holds in the playground for
what loses the most, and a script stays a script for the rest: `deleteMany({})`, a `renameCollection` that drops its
target and a pipeline with `$out` run as written. Mongoster confirms
nothing here. Rejected: confirming every write (a script of a hundred writes would ask a hundred times), and one
confirmation of the whole script before it starts (what a script will do cannot be known without running it).
*Decided by the author on 2026-11-18; answers the first part of Q13.*

## D41 — A new user's password passes through the window, once

The password of a server user that Datardo creates or changes is typed or generated in the dialog, sent once to the
main process, and shown once after the write with **Copy password**; it is kept nowhere when the dialog and its
notification are closed, and it is written `***` in the steps, the confirmation and the Log (`user.create`,
`user.change-password`). This is the one exception to R14.3, which says so: a password the user is choosing has to be
typed somewhere, and a saved secret still never reaches the window. The threat is T21, accepted. Rejected: generating
every password in the main process and never showing it (the user must hand it to whoever will use it).
*Decided by the author on 2026-11-18; answers the first part of Q31.*

## D42 — A GridFS file opens in the system's program, for a list of extensions

**Open** writes a temporary copy of the file and hands it to the program the system has for it, only when its
extension is in the list of 22 that `gridfs.open` gives: documents, pictures, sound and archives, never a program or
a script. Every other file is downloaded where the user says, and opened by the user. The copies are deleted at
quit. An SVG is previewed as an image, where nothing runs. A document can still exploit its viewer: T20, accepted in
part, as for a file received by mail. Rejected: **Download** only (a picture stored in a bucket is opened many times
a day). *Decided by the author on 2026-11-18; answers the first part of Q32.*

## D43 — The console's history is kept on disk

The commands typed in a Redis console are remembered for each connection across starts, in the connection's state
file, up to `datardo.console.historySize` (500; 0 keeps none). Secret arguments are never written
(`console.secret-arguments`), **Clear history** empties it (`console.clear-history`), and it is deleted with the
connection ([D34](#d34--removing-a-connection-removes-what-datardo-keeps-about-it)). It holds the values the user
typed, in clear text, in the user's profile, like the undo history: T22, accepted. Rejected: memory only (the history
of a console is what makes it quick the next day).
*Decided by the author on 2026-11-18; answers the first part of Q33.*

## D44 — Datardo says when a newer version exists, and installs nothing by itself

At start, and once a day while it stays open, Datardo asks GitHub for the latest release of its repository and, when
it is newer than the one running, shows a notification with **Download**, which opens the release's page in the
system's browser (`window.check-update`). The user downloads and runs the installer. The request carries Datardo's
version and nothing about the user, the connections or the machine. It is the only call to the network that Datardo
makes by itself, and the setting `datardo.window.checkForUpdates`, on by default, turns it off (R14.9, T15); **Check
for updates** in About asks once, whatever the setting. Rejected: updating in place, which needs signed installers
([D45](#d45--the-installers-are-not-signed)); and nothing at all (a client of databases that is never updated keeps
its security fixes waiting). *Decided by the author on 2026-11-18; answers Q2.*

## D45 — The installers are not signed

No certificate is bought for now: the Windows installer is not signed, and the macOS application carries only the
ad-hoc signature that Apple silicon needs to run it, without notarization. Windows SmartScreen and macOS Gatekeeper
therefore warn at the first start, and the page of each release says how to open Datardo all the same and gives the
SHA-256 of every installer, so that a download can be checked against it. Updating in place is not possible without
signatures, and is not built (D44). The cost is known: some users will not get past the warning, and an installer
that was altered cannot be told from the real one except by its checksum (RS8, and
[what is not defended](security.md#what-is-not-defended)). Signing is taken up again by a new decision when Datardo
has users who ask for it. Rejected for now: signing from the first public release, and from M0.
*Decided by the author on 2026-11-18; answers Q3.*

## D46 — A public repository, the MIT license, reports through GitHub

Datardo's source is public on GitHub under the MIT license, like Mongoster's (`LICENSE`). A vulnerability is reported
in private through GitHub's private vulnerability reporting, the **Report a vulnerability** button of the
repository's **Security** page, as [`SECURITY.md`](../SECURITY.md) says; that file replaces the last sentence of
[D28](#d28--these-documents-and-the-rules-they-chose). The licenses allowed for dependencies
([D22](#d22--dependencies-from-a-list-with-their-licenses-checked)) all let Datardo be distributed under MIT, with
their notices in the installer. The address of the repository is given by [D48](#d48--the-repository-is-githubcomriccardoflpdatardo). Rejected: a private
repository until a release, and a license that shows the source without letting it be shared.
*Decided by the author on 2026-11-18; answers Q5.*

## D47 — The Unlicense joins the allowed licenses

`ssh2`, which D22 lists, needs `tweetnacl`, whose license is the Unlicense: a dedication to the public domain, with
no condition to meet. It is added to the licenses allowed for what Datardo bundles, and its notice ships with the
others. This adds to the list of [D22](#d22--dependencies-from-a-list-with-their-licenses-checked), which is otherwise
unchanged. Rejected: replacing `ssh2` (no other SSH client for Node does tunnels as well), and allowing `tweetnacl`
alone by name (a license allowed once is a license allowed).
*Decided while building M0, on 2026-11-18: to confirm.*

## D48 — The repository is github.com/riccardoflp/datardo

Datardo's repository is `https://github.com/riccardoflp/datardo` (its origin is
`https://github.com/riccardoflp/datardo.git`). **Documentation** and **Report an issue** in About, the check for a
newer version (`window.check-update`, which asks this repository's latest release) and `SECURITY.md` point to it. It
is written once, in `src/shared/product.ts`. This completes
[D46](#d46--a-public-repository-the-mit-license-reports-through-github), whose address was still to be given.
*Decided by the author on 2026-11-18; answers Q21.*

## D49 — A changed password of the connection's own user can be saved in the connection

When `user.change-password` changes the password of the user a connection signs in as, its notification offers
**Save in the connection**, which keeps the new password in that connection's secrets
([D26](#d26--secrets-are-encrypted-with-a-key-of-the-systems-keychain-or-not-kept)) without asking for it again. It is
offered, not done: the user may be changing it for another reason. The password still passes through the window once
([D41](#d41--a-new-users-password-passes-through-the-window-once)) and nowhere else. Rejected: leaving the saved
connection alone, which makes the next connect fail.
*Decided by the author on 2026-11-18; answers what was left of Q31.*

## D50 — A GridFS file is replaced after the new one is uploaded

**Replace** in `gridfs.upload` finds the files with the same name first, uploads the new file, and deletes the old
revisions only once the new one is complete. If the upload fails or is cancelled, the old revisions stay. For a moment
both exist, and reading by name gives the newest, which is the new one. Rejected: Mongoster's order (delete, then
upload), which loses the file when the upload fails.
*Decided by the author on 2026-11-18; answers what was left of Q32.*

## D51 — One playground at a time, and console replies as the server sends them

Two answers the cards already gave are confirmed. One playground runs at a time, in its own process, with no memory
limit of Datardo's (`playground.run`): a script that exhausts the memory ends its process and nothing else. The Redis
console shows a reply as the server sends it, secrets included (`CONFIG GET requirepass`): the user asked for it; it
is never written in the Log, in the console's history on disk or in a notification (`console.reply`,
`console.secret-arguments`). Rejected: one run per tab, a memory limit, and masking replies on screen.
*Decided by the author on 2026-11-18; answers what was left of Q13 and Q33.*

## D52 — Electron stays, after M4

Once M0 to M4 were built, the author weighed again Tauri 2 with a Rust core, the stack of Agentardo, and kept
Electron ([D1](#d1--a-desktop-application-of-its-own-on-electron) and
[D2](#d2--typescript-everywhere-mongoster-is-ported-not-rewritten-in-a-clean-room) stand). What was built is reused
whole, Mongoster's Node core (its backups and archive format, the playground's process, the MCP server) is still ported
rather than rewritten, and the UI tests drive the window on the three systems. Rejected: Tauri 2 with the window in
TypeScript and the core in Rust (about a quarter of what was built rewritten, and every later area that is not a view
written in Rust), and Tauri 2 with everything in Rust. The cost stays D1's: an installer of about 100 MB.
*Decided by the author on 2026-11-19. Replaced by [D75](#d75--tauri-2-with-a-core-in-rust-the-window-stays-react).*

## D53 — The tree counts estimates, and a Redis database opens on its name and expands on its arrow

The tree is built as its cards say (M8). Beside each collection is its estimated count
(`estimatedDocumentCount()`, at most 5 seconds each, for the first 500 collections of a database; views, time
series and system collections have none, and a count that fails shows nothing) (`tree.count`). Clicking the name of a
Redis database, or `Enter` on it, opens its keys tab and scans nothing; only its arrow, `Right` or a double click
expands it and starts the scan (`tree.redis`, `tree.keyboard`). The databases that hold no key, other than `db0` and
the database the connection opens first, are folded under one last node **<n> empty databases** (`tree.redis`). A
prefix with one key is not a namespace: that key is found in the keys tab of its database (`tree.namespaces`).
Rejected: an exact `countDocuments` per collection (a scan of each collection when the tree opens), a scan when a
database's name is clicked, every database listed whatever it holds, and a namespace for every prefix.
*Built in M8 on 2026-11-19 as the cards say; answers Q23 unless the author decides otherwise.*

## D54 — Connections are exported in Datardo's format; Mongoster's files are still read

**Export connections…** writes Datardo's own format, Compass's, or a list of connection strings; never Mongoster's
(`connection.export`, `connection.write-file`). **Import connections…** still reads the files Mongoster 0.8.0 exports,
and a MongoDB connection of such a file with a Redis address for redis-oplog (`redisOplog.url`) is linked to the saved
Redis connection with the same host, port and user name, or to a Redis connection added for that address, named
`<host>:<port>` and put in the same folder (`connection.import`, `connection.read-file`). Rejected: writing
Mongoster's format too, which Datardo would then have to keep writing, and importing the Redis address as settings
of the MongoDB connection, which Datardo's link by id (D17) has no place for.
*Built in M7 on 2026-11-19 as Q18 proposes; answers Q18 unless the author decides otherwise.*

## D55 — The writes published for redis-oplog are those whose plan says so

A write to documents is published for redis-oplog when its plan's `publishes` is true and its MongoDB connection is
linked to a Redis connection, for the databases and collections of its scope (`oplog.publish`, `oplog.scope`): the
edits, inserts and deletes of documents, the updates and deletes of many, the restore of a version, the column
actions, the playground's writes, and the undo of documents (`undo.revert`, `undo.last`). The runner reads the `_id`s a
write by filter matches before its step, and sends the events after the steps, in the background, in the order of the
writes of each MongoDB connection. Not published, as Mongoster's README lists them: importing and generating
documents, copying a collection, restoring a backup, the writes of the comparison of two collections, GridFS, `$out`
and `$merge`, `runCommand`, and drops; their plans say `publishes: false`. Rejected: publishing every write to
documents, as Mongoster's promise says (events for writes of thousands of documents that a Meteor app would read
again one by one, and none known for `$out`, `$merge` or `runCommand`).
*Built in M11 on 2026-11-19 as the cards say; answers Q4 unless the author decides otherwise.*
*Replaced for copying a collection by [D86](#d86--copies-and-moves-of-collections-are-published-for-redis-oplog).*

## D56 — Skip and Limit are fields of the bar, an empty filter shows an estimate, and the time limit is a setting

The query bar is built as its cards say (M9). **Skip** and **Limit** are fields of their own, and the paging moves
inside their result (`query.bar`, `query.run`, `table.page-window`). An empty filter on a collection shows the count
the collection keeps of itself (`estimatedDocumentCount()`), marked as an estimate by its tooltip, and a click counts
exactly; a filter, a view or a time series collection is counted with `countDocuments` (`query.count`). The time
limit of a query is the setting `datardo.query.timeLimitSeconds`, 60 by default, and a query the server stops at it
says so with the number of the setting (`query.run`). Cells show mongosh text with its quotes (`table.cell-text`).
Rejected: the page size and the page as the only way to skip documents, as Mongoster had; an exact count of every
collection, which scans it; a fixed time limit.
*Built in M9 on 2026-11-19 as the cards say; answers Q24 unless the author decides otherwise.*

## D57 — A change of what a tab shows is a Derivation; one Datardo remembers is an Operation with an app step

The table is built as its cards say (M10). A change that only rewrites the query of the tab is a Derivation that the
window carries out and then runs the query: a header clicked sorts (`table.sort`), as a drop on the bar or the
builder writes the filter (`query.drag`, `query.builder`). A change that Datardo remembers for the collection is an
Operation whose plan has an app step that keeps it in `state/<connection id>.json`: expanding and
collapsing a column, hiding, showing, moving, pinning and resizing columns (`table.expand`, `table.collapse`,
`table.arrange-columns`). The aggregate area follows the same line when it is built: `aggregate.sort-column` is an
Operation only if what it changes is kept in a file. Rejected: every change of the view as an Operation, which would
fill the Log with sorts, and every one as a Derivation, which would leave the remembered layout without a step that
can fail and say so.
*Built in M10 on 2026-11-19 as the cards say; answers Q25 unless the author decides otherwise.*

## D58 — The undo of a key keeps its whole dump and gives back the time it had left

A write to keys is recorded with the `DUMP`, `PTTL` and `TYPE` of each key it touches, read before its steps, whatever
part of the key the write changes; the size of a key is not asked first with `MEMORY USAGE`. A write whose dumps turn
out larger than the undo history keeps asks whether to go on without undo, as D35 says. Undoing gives back each key
with `RESTORE … REPLACE` and the time it had left when it was read, not the moment it would have expired. The details
of an operation show the type, the size and the expiry of each key, not its value. Rejected: asking the size of every
key first (one more command a key, for a question the dumps already answer), and dumping only the field a write
changes (a second format of undo for each type).
*Built in M11 and M13 on 2026-11-19 as Q14 describes; answers Q14 unless the author decides otherwise.*

## D59 — Search and the references are read in the main process, as work on the status line

The reads of the Search documents page (`search.collections`, `search.scan`) and of the references of a database
(`relation.read`) are carried out by the main process, in `src/main/search-run.ts` and `src/main/relation-read.ts`,
with the cursors the engines keep (`openCursor`, `cursorNext`, `closeCursor`): three collections at a time for a
search, six for a sample. Each read is work on the status line with **Cancel**, and what it finds reaches the window
through two slices of the app's state, `search` (by tab) and `relation` (the references kept, and the diagram tabs).
No worker thread is started: the time goes in waiting for the server, and matching a batch of 500 documents takes
far less than the batch takes to arrive. Rejected: a worker in `src/runner/workers`, which M34 names as a module,
for one more boundary to cross with every batch and nothing it would take off the main process.
For these pages Q36 is followed as it reads: a search has no time limit, only **Stop**, and the diagram says
*relations*.
*Built in M34 on 2026-11-21; unless the author decides otherwise.*

## D60 — What a search tab and a diagram tab were given is kept with the tab

The Search documents page keeps its input (the text, the mode, **In**, **Collections**, the options and **Read**) in
the memory of its tab, as one choice named `search`; the Relationship diagram keeps **Sample**, **Keys only**, the
boxes moved and the scale as one choice named `diagram`. Both are sent once they settle, as the server pages do, so
`tabs.json` keeps its version and no migration is needed. What was found is not kept: a search tab restored shows its
input and searches on `Enter`, a diagram tab restored samples again. Rejected: keeping the documents found or the
references sampled on disk, which would keep values of the deployment where the cards keep none.
*Built in M34 on 2026-11-21; unless the author decides otherwise.*

## D61 — The references kept are forgotten after a rename or a drop

The main process follows what the window starts (`followIntents` in `src/main/bridge.ts`) and, after
`manage.rename-collection`, `manage.drop-collection` or `manage.drop-database` is done, forgets the references found
for the database, which the next collection tab or diagram finds again; **Refresh** of the tree island makes them
old, and a connection disconnected or removed forgets its own. This answers the part of Q84 on references. Rejected:
an After step on each card of the manage area, which would make three cards of M21 name an action of M34.
*Built in M34 on 2026-11-21; unless the author decides otherwise.*
## D62 — Schema and Explain read again each time they are shown, and Schema analyzes the find filter in Aggregate

The Schema and Explain sections are built as their cards say (M23). Each reads from the server when it is shown and
connected, as the Indexes section does: Schema samples again (`schema.sample`), Explain explains again
(`explain.run`), and Explain also when its tab becomes active again, so that a pipeline changed in the editor and
explained from there is shown as it is. The last result stays on screen, dimmed, while the new one is read. In
**Aggregate**, the Schema section analyzes the documents of the filter that **Find** keeps for the tab, not those of
the pipeline. The chart part of Q26 is left to M24. Rejected: keeping the last result until **Analyze** or
**Explain** is pressed, which shows a sample or a plan that may no longer be true; sampling the output of the
pipeline, which can be of any shape and which Schema's card does not describe.
*Built in M23 on 2026-11-21 as Q26 describes; answers the Schema and Explain part of Q26 unless the author decides
otherwise.*

## D63 — The Chart section draws again each time it is shown, once its first field is chosen

The Chart section is built as its card says (M24). When it is shown and connected, **Data** follows the mode of the
query bar and, once the category, the x axis or the field of a histogram is chosen, the chart is drawn again
(`chart.draw`), as Schema samples again and Explain explains again (D62): a chart of a filter or a pipeline changed
since is never shown as if it were still true. While it runs, the chart drawn before stays, dimmed. Histograms and
dates by a unit need MongoDB 5.0, as the card says, and are refused before anything is sent on an older server.
Rejected: keeping the last chart until **Draw** is pressed, which shows numbers that may no longer be true.
*Built in M24 on 2026-11-21 as Q26 describes; answers the Chart part of Q26 unless the author decides otherwise.*
## D64 — An index a slow query suggests, the profiler turned on, and read-only, as each card says

Q30 is settled as the cards describe, each page keeping its own control (M30). On the Monitor page, **Create index…**
of a slow query is `monitor.create-suggested-index`: it reads the indexes of the collection, refuses when one has the
same keys in the same order, and asks before it builds the index with no options, which the server names. In the
Index advisor, **Create index…** opens `index.create`, the index dialog filled with the keys of the advice, where
options and a name can be chosen. The profiler is turned on in the advisor by `advisor.turn-on-profiler` (level 1 at
the server's threshold, with its confirmation) and set on the Monitor page by `monitor.set-profiler` (any level and
threshold, no confirmation). On a read-only connection the Monitor page disables its writing controls with *The
connection <name> is read-only.* as tooltip and has no **Kill…** on the rows; the advisor disables **Create index…**,
**Hide**, **Unhide** and **Drop…** with *The connection is read-only* and does not show **Turn on…**; every one of
these Operations also refuses on such a connection. Rejected: one Operation for both pages, which would give the
Monitor page a dialog where its card asks for one confirmation, or the advisor a build with no choice of options;
one rule for read-only, which would change the cards of both pages.
*Built in M30 on 2026-11-21 as Q30 describes; answers Q30 unless the author decides otherwise.*

## D65 — The colors of sketch A1, with more contrast between the surfaces

The window takes the palette of sketch A1 (the canvas of the UI sketches), which the first milestones had left for a
neutral blue: a teal accent (`#4FD1B5` in the dark theme) for the primary action of a view, the selected tab and the
focus; islands of their own color on a darker canvas, each with a border that can be seen; the color of a connection
(`connection.set-color`) on the border of the connection island and on the dot of its tabs; and syntax colors that
tell a key, a string, a number and an operator apart at a glance (green strings, orange operators, blue numbers). The
steps between the canvas, an island, a raised surface, a hovered row and a selected row are wider than before, so
that what is selected is never only a shade away. Every color stays a token (R10.2), and both themes keep text at
4.5:1 and the borders of fields and the focus at 3:1 against what they are drawn on (R10.10). Buttons have three
weights: one primary per view, filled with the accent; secondary ones with a border; and plain ones, with no border
until hovered, for the toolbars. Rejected: keeping the blue palette with more contrast (B), and indigo with amber (C),
both shown to the author on 2026-11-21; Tailwind, weighed again on the same day and left out, since the faults seen
come from the tokens and from a few rules, not from how styles are written: [D3](#d3--react-for-the-window-styles-from-tokens-no-component-library)
stands.
*Decided by the author on 2026-11-21, for M36.*

## D66 — Inter and JetBrains Mono, shipped with Datardo

The text of the interface is set in Inter and code in JetBrains Mono, the fonts of sketch A1, shipped inside the
application (`@fontsource-variable/inter`, `@fontsource-variable/jetbrains-mono`) so that Datardo looks the same on
Windows, macOS and Linux and never fetches a font from the network. Their license, the SIL Open Font License 1.1,
joins the licenses allowed for what Datardo bundles, and their notices ship with the others. This adds to the list of
[D22](#d22--dependencies-from-a-list-with-their-licenses-checked), which is otherwise unchanged. The system fonts stay
as the fallbacks. Rejected: the system fonts alone (Segoe UI, San Francisco and the Linux defaults differ in width,
which moves every layout from one system to another); fetching them from a font service (Datardo works offline).
*Decided by the author on 2026-11-21, for M36.*

## D67 — The tools of the build take the fixed `glob` and `minimatch`

`npm audit` reported 24 moderate advisories, all in the tools of the build and none in what Datardo bundles: `glob`
from 9.0.0 to 14.0.1 (GHSA-3g3m-2fjr-6pw4) and `minimatch` from 7.0.0 to 11.0.0 (GHSA-g3hv-75wg-m249), reached through
`electron-builder` (`app-builder-lib`, `@electron/universal`) and `license-checker-rseidelsohn` (`@npmcli/arborist`).
The latest versions of those two tools still ask for them. The `overrides` of `package.json` give them `glob` 14 in
place of 13 and `minimatch` 11 in place of 9 and 10, whose interface they use unchanged; the older majors that other
tools ask for, outside the advisories' ranges, are left as they are. No dependency is added, and the list of
[D22](#d22--dependencies-from-a-list-with-their-licenses-checked) is unchanged. Each override is removed once the tool
that needed it asks for a fixed version itself. Rejected: `npm audit fix --force` (it would go back to
`electron-builder` 25.1.0 and `license-checker-rseidelsohn` 4.4.2, older majors); leaving the advisories (they are not
in the product, but `npm audit` would keep hiding a real one among them).
*Decided on 2026-11-24, when the author asked for the advisories to be fixed: to confirm.*

## D68 — What of Mongoster 0.9.0 and 0.10.0 comes to Datardo

Datardo was written from Mongoster 0.8.0. Mongoster 0.9.0 and 0.10.0 came after it, and M37 to M42 bring what they
added, adapted to Datardo's islands: the fixes of Mongoster's security audit (M37,
[D73](#d73--the-fixes-of-mongosters-security-audit-and-the-fuses-of-the-packaged-application)), eleven colors and a
custom one for connections, and colors of their own for databases and collections (M38,
[D69](#d69--colors-of-databases-and-collections-eleven-presets-and-a-custom-color)), exclusions from searches and
several nodes selected in the tree (M39,
[D70](#d70--an-exclusion-from-searches-is-kept-on-the-connection-and-is-not-an-access-control)), the query beside the
results (M40, [D71](#d71--the-query-beside-the-results-is-a-setting-and-its-pane-takes-its-room-from-the-table)), and
conditional formatting (M41, M42, [D72](#d72--formatting-rules-in-the-inspector-island-kept-in-a-file-of-their-own)).
Not ported: the seventeen color themes of 0.9.0 and their previews in the empty tab area, since Datardo keeps the look
of sketch A1 ([D65](#d65--the-colors-of-sketch-a1-with-more-contrast-between-the-surfaces)); the menus `File`, `Edit`,
`View`, `Tools` and `Help` of its title bar, since Datardo's top bar has Go to
([D5](#d5--the-window-draws-its-own-frame)); and what belongs to its hosts (workspace settings of VS Code, the port
shared between windows, links in notifications, its own file protocol). Rejected: porting the themes as sets of tokens
over the A1 surfaces, and High Contrast alone, both offered to the author.
*Decided by the author on 2026-11-24.*

## D69 — Colors of databases and collections, eleven presets and a custom color

A connection takes one of eleven presets (red, orange, yellow, green, blue, purple, and now pink, teal, indigo, brown,
gray) or a custom `#rrggbb` from the dialog **Choose a color** (`connection.custom-color`). A MongoDB database, a
Redis database and a collection, view or GridFS bucket can have a color of their own, which wins over what is above
it (`tree.color-of`); they are kept as maps on the connection's entry (`databaseColors`, `collectionColors`), so that
the connection's export carries them and its removal removes them, as in Mongoster. Datardo draws every color
itself, so a custom color is exact everywhere, and the nearest preset is needed only to write a Compass file. A
color reaches an icon of the tree or of a tab only when it is the database's or the collection's own: the
connection's color alone stays on its island, its group of tabs and its card, as `connection.set-color` already
said, so that the tree stays calm. The five new presets have tokens in both themes held to R10.10 like the six.
**None** on a database looks the same as no color, since the connection's color never reaches an icon: only
**None** is offered there. Rejected: coloring the tree with the connection's color (Mongoster does, in VS Code's
tree); colors of Redis namespaces (a namespace is a part of a key's name, not something the server keeps).
*Decided by the author on 2026-11-24 for the Redis databases; the rest is Mongoster's proposal 0001, adapted:
to confirm.*

## D70 — An exclusion from searches is kept on the connection and is not an access control

A connection of either engine, and a MongoDB database, collection, view or bucket, can be excluded from searches
(`tree.exclude-from-searches`): the tree's filter, Search documents on a connection or a database and the lists of
the MCP server skip it, and it stays in the tree, dimmed, and in Go to, which finds it by its name. Naming it still
works everywhere, the MCP server included: an exclusion keeps noise out of searches, it does not hide data, and
[security](security.md) says so (T9). The exclusions are kept on the connection (`excluded`, `exclusions`), carried by
its export. Several nodes of a MongoDB connection can be selected in the tree (`tree.select`), to be excluded or
included together; the other entries of the menu act on one node. Rejected: excluding Redis databases or namespaces
one by one (nothing searches across them).
*Decided on 2026-11-24 from Mongoster 0.9.0: to confirm.*

## D71 — The query beside the results is a setting, and its pane takes its room from the table

`datardo.query.position` puts the query bar (or the stages of a pipeline) above the table or in a pane at its right,
inside the main island, left of the inspector island (`query.position`). It is one choice for every collection tab,
as in Mongoster; the pane's width is window state (`queryPaneWidth`). The pane takes its room from the table only:
the islands keep theirs ([`nav.layout`](features/nav.md#navlayout--how-the-islands-share-the-window) is unchanged), and
when the table would get less than 360 pixels the query goes above for the moment, with its toggle saying why. **Update
many…**, **Delete many…**, **Explain** and **Code** move into the query bar, so that they follow the query.
Rejected: a pane of the inspector island (the user chose the main island); narrowing the inspector island first
([Q142](#open-questions)).
*Decided by the author on 2026-11-24.*

## D72 — Formatting rules in the inspector island, kept in a file of their own

The rules of conditional formatting are edited in a **Formatting** view of the inspector island
(`table.formatting`, `nav.inspector`), beside the selection, so that the table keeps its width and changes while a
rule is edited. They use the eleven presets, never a custom color, mixed at 12 % into a row and 28 % into a cell
with tokens of their own (`--color-format-<preset>`), since the connections' tokens fail R10.10 at those shares. The
matcher of conditions is Datardo's own, pure, for display only (`table.match`); no library is added. The rules are
kept in `formatting.json`, a versioned file of their own ([data](data.md#the-data-folder)), not with the state of a
connection, which may be lost. A collection's rules follow a rename and go with a drop made from Datardo, a database's
with its drop, a connection's with its removal; Mongoster keeps them after a drop, but nothing would list them
afterwards. Rules are exported to and imported from `.datardo-formatting.json`, which reads Mongoster's
`.mongoster-formatting.json` too. Rejected: a pane between the table and the inspector island (offered to the
author); the connections' tokens for the formatting colors.
*Decided by the author on 2026-11-24 for the place; the rest from Mongoster's proposals 0002 and 0003: to confirm.*

## D73 — The fixes of Mongoster's security audit, and the fuses of the packaged application

What Mongoster's audit found (its commit `eaff767`) is fixed in Datardo where it applies: the MCP server answers at
most 20 messages of a batch, refuses `system.*` collections, the stages that are not a plain read and `$out` or
`$merge` nested in another stage, and with `datardo.mcp.readData` off gives no value at all, not even in a count, a
validator or a server's error (R5.6, R14.7); a folder backup percent-encodes its names as mongodump does, and a restore
offers no system database and creates no TTL index on documents that were already there (`backup.folder-layout`,
`backup.restore`); the data folder and the temporary copies of GridFS files are readable only by the user (R14.11);
the main process opens a file only when this session wrote it and its type opens as data, and shows anything else in
its folder (R14.10); the packaged application has Electron's fuses, `runAsNode`, `NODE_OPTIONS` and `--inspect` off,
`onlyLoadAppFromAsar` and cookie encryption on, and asar integrity off while the installers are not signed
([D45](#d45--the-installers-are-not-signed), R14.12). The import of connections lists what each one weakens.
Rejected: keeping Redis error texts out with `readData` off (they quote the command, which the assistant wrote).
*Decided on 2026-11-24, when the author asked for Mongoster's new features to be planned: to confirm.*

## D74 — A milestone may change a card an earlier one built

A card is changed in place, never copied: its lines say what Datardo will do, its **Differs** line what the code does
today, each with the milestone that changes it, and the acceptance lines the code does not meet end with
*(differs)* ([feature contract](feature-contract.md#a-card-that-changes-after-it-was-built)). The milestone lists it
in its **Features** marked *(changed)*, beside the milestone that built it, and the index shows both; `roadmap.py`
takes the list from the `changes` of the milestone, and `catalog.py` accepts a card in several milestones only when
the later ones mark it. A card that one milestone names by itself is no longer taken by an earlier milestone that
takes its whole area. Rejected: a copy of the card for the new milestone (two cards for one function), and moving the
card to the new milestone (the history of the earlier one would change).
*Decided on 2026-11-24 for M37 to M42: to confirm.*

## D75 — Tauri 2 with a core in Rust; the window stays React

Datardo becomes a Tauri 2 application, the stack of Agentardo. Everything that is not drawing (the runner, the
features, the engines, storage, the scheduler, the MCP server) is Rust; the window stays React and TypeScript, drawn by
the system's web view, and the views already built are reused and improved. Why: performance (no Chromium and no Node
beside the window, so less memory and a faster start; schema analysis, comparisons, CSV and backups run on threads with
no garbage collector) and a sturdier base (types and lifetimes checked when building, outcomes matched exhaustively, no
`undefined`). This replaces [D1](#d1--a-desktop-application-of-its-own-on-electron), the first sentence of
[D2](#d2--typescript-everywhere-mongoster-is-ported-not-rewritten-in-a-clean-room) and
[D52](#d52--electron-stays-after-m4); Mongoster may still be read, and its behavior is ported into Rust. Rejected:
Electron with the core in a Rust process beside it (the installer and the memory stay those of Chromium); a native Rust
interface with egui, as Gitardo Desktop (the window built through 42 milestones would be thrown away). The cost: the
core, about 170,000 lines of TypeScript, is written again; three system web views to test (WebView2, WKWebView, and
WebKitGTK, which is slower than Chromium on large tables); the tests of the window leave Playwright (Q147).
*Decided by the author on 2026-11-25.*

## D76 — Every feature is a Rust function; the window draws

The [feature contract](feature-contract.md) keeps its shape: a feature is a pure Rust function that returns an outcome
(ask, read, refuse or run), and only the runner changes anything
([D9](#d9--every-feature-is-a-function-and-the-runner-carries-it-out)). Every Operation and Read, and the Derivations
they use, are Rust, in crates with no driver and no Tauri, as `features` and `shared` are today; so is the reducer of
the app's state that the core keeps. The window keeps its components, its styles and its editor, and the code it calls
while it draws: the Views, the texts of the interface, the types of what crosses the bridge, and the mirror of the
app's state it reduces from the core's events, each checked against the core by tests on the same cases. Text from the user is parsed in the core by one Rust parser and never evaluated; the
window keeps a TypeScript tokenizer of mongosh syntax and Redis commands only to color and complete in CodeMirror, tested
against the same cases. Rejected: the features left in TypeScript in the window (the core would check plans the window
builds, and half of the product would keep its present base). The cost: a parser in two languages, for two jobs.
*Decided by the author on 2026-11-25.*

## D77 — The Rust application is built beside the Electron one, then replaces it

The Tauri application is built from a new start on the branch `rust` of this repository, area by area, from the same
cards; `main` keeps the Electron application, which gets fixes only, merged into `rust` as they land. When the Rust
application meets every card's acceptance lines, it replaces the Electron one in one release, which opens the same
data folder and the same stored files with their migrations ([data](data.md)); the secret storage is read once from
Electron's format (Q148). Before its first area, the branch writes again for Rust the architecture, the code rules, the
feature contract and the testing page. Rejected: moving the Electron application to Rust one area at a time (usable at
every step, but a core in two languages and a bridge between them for months). The cost: for months two products, the
new one incomplete, and every fix of `main` merged into a branch that moves away from it.
*Decided by the author on 2026-11-25; the branch `rust` was confirmed the same day.*

## D78 — The playground runs in QuickJS, in a process of its own

The code of a playground runs in QuickJS, embedded through `rquickjs`, in a process of its own: the Datardo binary
started again for the run, given nothing but messages, and ended by **Stop**, as today
([architecture](architecture.md#processes-and-threads)). Each call to the database goes as a message to the core, which
runs it through the engine. The script sees what it sees today, the names of the runtime and of the language, with no
module, file, timer or network: QuickJS has none unless they are given, and none is. The process, not the engine, is
what keeps the script from the core and its secrets, since QuickJS is written in C. Datardo then ships no Node at all.
Rejected: a Node runtime shipped beside Datardo (the runtime of the playground reused as it is, but about 40 MB more in
the installer and a Node to keep updated); V8 through `deno_core` (long builds and a larger binary, for scripts that
gain little from its speed); QuickJS on a thread of the core (no second process, but a fault of the engine would reach
the core). The cost: the runtime of the playground is moved to another engine (Q150), and a script that is heavy on
computation runs slower than in Node.
*Decided by the author on 2026-11-25; the process of its own is to confirm.*

## D79 — The crates of the core

The rule of [D22](#d22--dependencies-from-a-list-with-their-licenses-checked) holds for Cargo: what runs is what
`Cargo.toml` lists, from crates.io, pinned by `Cargo.lock`, every license checked by `cargo deny` against the allowed
list, the notices in the installer. The list at the start: `tauri` 2, `tokio`, `serde` and `serde_json`; `mongodb` and
`bson` (the official driver; `bson` keeps `Int32` and `Double`, `Long` and `Decimal128` apart, and writes canonical
Extended JSON); no Redis client crate: the engines speak RESP2 and RESP3 themselves, for the plain client, the console and pub/sub
alike, so that every reply keeps its type and its bytes; `rustls` with `tokio-rustls` and `rustls-native-certs` for TLS;
`russh` for the tunnels; `tokio-util` and `futures-util`; `keyring` for the key of the secret
storage ([D26](#d26--secrets-are-encrypted-with-a-key-of-the-systems-keychain-or-not-kept) stands: the file is
encrypted with a key the keychain holds, and only Electron's `safeStorage` goes); `ts-rs` for the types of the bridge;
`rmcp` for the MCP server; `rquickjs` for the playground; `@tauri-apps/api` in the window, the only package it gains ([D78](#d78--the-playground-runs-in-quickjs-in-a-process-of-its-own)). The window keeps the
packages of D22 that draw. The crates Tauri brings have licenses outside the allowed list (Q149, answered by [D81](#d81--the-licenses-the-crates-of-tauri-and-of-the-drivers-bring)).
*Decided on 2026-11-25 while recording D75 to D78: to confirm.*

Added while porting, on 2026-11-26: `regress` 0.12 with `utf16` for JavaScript's regular expressions (search, the
table's filter matching, the GridFS filter), which match by UTF-16 code units as V8 does; `flate2` for the gzip of
the undo history; `aes-gcm` for the secret storage, and `aes`, `cbc`, `pbkdf2`, `sha1` and `windows-dpapi` to read
Electron's `safeStorage` once (Q148); `sha2`, `getrandom`, `zeroize` and `tempfile` beside them (`sha1` also gives the undo history its fingerprints, as Node's `crypto` did); `pkcs8` for
encrypted client keys of TLS; `tauri-plugin-dialog`, `tauri-plugin-opener` and `tauri-plugin-clipboard-manager`
for the dialogs, opening links and files, and the clipboard, used by the core only (the page gets none of their
permissions); `tauri`'s feature `tray-icon` for the icon in the system's tray (`window.tray`), and
`tauri-plugin-notification` for the system's notifications (`task.notify`, `runner.notify`), used by the core only as
well. All are MIT or Apache-2.0 (`tauri-plugin-notification` and what it brings, `notify-rust`, `zbus`,
`mac-notification-sys` and `tauri-winrt-notification`, checked with `cargo metadata`).

Added for M48, by [D87](#d87--the-playgrounds-scripts-are-rewritten-with-babel): the packages `@babel/parser`,
`@babel/generator` and `@babel/types` (7.29.14, MIT, with `jsesc` and the `@jridgewell` packages the generator brings,
MIT), bundled into the runtime of the playground for QuickJS; `acorn` leaves the list, which nothing imports any more.

## D80 — On `rust`, the Electron application and its TypeScript core are removed

Once every feature file the core used was ported ([D76](#d76--every-feature-is-a-rust-function-the-window-draws)) and
the Tauri application started, opened the data folder and drew the window, the branch `rust` deleted the TypeScript
core and Electron, as [D77](#d77--the-rust-application-is-built-beside-the-electron-one-then-replaces-it) planned:
`src/main` (but for the runtime of the playground, which `core/playground` bundles for QuickJS), `src/runner`,
`src/engines`, `src/storage`, `src/preload`, the feature files only they used, their tests, and the configuration of
`electron-vite`, `electron-builder` and Playwright. `npm run dev` starts `tauri dev`. The packages of D22 that go:
`electron`, `electron-builder`, `electron-vite`, `redis`, `ssh2` and `@types/ssh2`, `json5` (imported nowhere already),
`@playwright/test` and `axe-core`; `mongodb` stays, for the tests and the scripts of the fixtures only (its BSON), as a
dev dependency. The crates of D79 that were not needed: `rmcp`, since the MCP server speaks JSON-RPC over plain HTTP
POST as the TypeScript one did, which a handler on tokio does in a few hundred lines and keeps what a client sees
the same, where `rmcp` would have brought its own sessions and event streams and `axum`, `hyper` and `tower`; and
`ts-rs`, since the Rust types mirror the TypeScript ones and tests compare their JSON. Added and not named in D79:
`base64` and `keyring-core` (MIT or Apache-2.0). The cost: the tests that drove the window through Electron
(`test/ui`) do not run until a WebDriver drives the Tauri application (Q147); their specs stay as the record of what
the window must do. `main` keeps the Electron application until `rust` is merged.
*Decided while porting, on 2026-11-26: to confirm by the author.*

## D81 — The licenses the crates of Tauri and of the drivers bring

[D22](#d22--dependencies-from-a-list-with-their-licenses-checked)'s list of licenses stays, and `deny.toml` adds to it
what the crates of the core bring. Allowed for every crate: Unicode-3.0 (`unicode-ident` and the ICU crates) and Zlib
(`miniz_oxide`, `bytemuck`, `tinyvec`, the `objc2` crates of macOS), both permissive and met by their notice. Allowed
only for the crates named, as exceptions of `cargo deny`, so that another crate under one of them stops the check and
is decided on its own: CDLA-Permissive-2.0 for the roots of `webpki-roots`; MPL-2.0 for `cssparser`,
`cssparser-macros`, `selectors` and `dtoa-short` (the HTML parser of Tauri's build) and `option-ext` (through
`dirs-sys`), a copyleft per file met by shipping those files unchanged with their notice; BSL-1.0 for `clipboard-win`
and `error-code`, the clipboard on Windows that `tauri-plugin-clipboard-manager` brings; Apache-2.0 with the LLVM
exception for `target-lexicon`, a tool of the build. Rejected: allowing all of them for every crate (no exception to
keep, but a new crate under MPL-2.0 or BSL-1.0 would pass unseen); writing the clipboard without the plugin to drop
BSL-1.0 (one license fewer, for a permissive one). The cost: the exceptions are kept by hand as the crates change.
*Decided by the author on 2026-11-26 (Q149).*

## D82 — The window's tests drive the real core through a test bridge, with Playwright

The specs of `test/ui` stay Playwright's, as [D24](#d24--tests-against-real-servers-and-the-built-application-driven-through-its-window)
has them: roles, names, `data-feature`, and axe-core on every page. Since Playwright drives no web view of Tauri, a
test starts the real core without a window (the Datardo binary built with the Cargo feature `test-bridge`, which the
installers never have, and started with `--test-bridge`), and the page, built by Vite, runs in Playwright's WebKit,
the engine of the web views of Linux and macOS, and in its Chromium, that of Windows. The page reaches the core
through the same messages as through Tauri, carried by HTTP requests and a stream of server-sent events on
`127.0.0.1`, written on tokio as the MCP server is, with no new crate. What a test did in Electron's main process
(the answers of the file dialogs, the clipboard, the folders and links opened, the window's size and zoom) goes to a
shell of the test in the core, which the test reads and sets through the same bridge. `@playwright/test` and
`axe-core` come back as dev dependencies. Rejected: driving the Tauri application through `tauri-driver` and
WebKitWebDriver with a WebDriver client (the real web view and its IPC, but the 68 specs written again, a new client,
and no macOS, since nothing drives WKWebView); both at once (left for later, as a few smoke tests of the real
application). The cost: the web view itself, Tauri's IPC and the frame of the window are not what the tests drive;
they are checked by hand before a release.
*Decided by the author on 2026-11-26 (Q147).*

## D83 — The check for a newer version uses `reqwest`

The one request Datardo sends to the network by itself, the check for a newer version (`window.check-update`), goes
through `reqwest` 0.13, in `datardo-engines`, without its default features (`rustls-no-provider`: no HTTP/2, no
proxy of the system, no compression, no cookies), on the `rustls` configuration the engines already build, with the
ring provider and the system's authorities. It sends the headers given and no other, reads at most the bytes allowed,
follows at most 20 redirects as `fetch` did, and never one from `https` to `http`. Rejected: an HTTP/1.1 client written
by hand on tokio (no new crate, but about 260 lines of HTTP, chunked bodies and redirects, to keep for a single
request). The cost: `reqwest` and what it brings (`hyper`, `hyper-util`, `hyper-rustls`, `tower` and the crates
under them) in the binary and in the licenses `cargo deny` checks: `rustls-platform-verifier`, which `reqwest` links
even with no provider, brings `webpki-root-certs`, the roots of `webpki-roots` as certificates under the same
CDLA-Permissive-2.0, allowed for it as [D81](#d81--the-licenses-the-crates-of-tauri-and-of-the-drivers-bring) allows it
for `webpki-roots`.
*Decided by the author on 2026-11-28 (Q153).*

## D84 — A Read can go on in the core, call after call

A Read whose page needs several calls (a scan's cursor, the next page of a value, the sections of Monitor) is a
**continuing read**: a Read with `next(context, result, args)`, which says what each call sends to the window (its
delta, or nothing for a call that only prepares the next) and what follows it: another call at once with the arguments it gives
(`Continue`), an end that **Scan more** or the like can resume with the arguments it gives (`Pause`), or the end
(`End`). The runner makes the calls one after the other, in one item of work, and sends each
delta to the window as it comes, on the channel `datardo:read`, with the identifier the window gave the read
in its intent (`read`). A delta is what is new since the call before (the rows found, the counters, the cursor),
never the whole page again, so that a table of 100,000 keys does not cross the bridge at every call; what the core
needs to go on (the names already found, the cursor) stays in the arguments of the next call and never crosses it. A
newer read with the same identifier stops the older one; `stopRead` stops it (**Cancel**) and keeps where it was, as
a read that failed keeps the call it failed at, and an intent with `resume` goes on from where it paused, was stopped
or failed, with `resume: true` and the arguments of the resume over those
kept, which the Read reads to start a new run; `stopRead` with `forget` drops it. The identifier of a read starts with its tab's and `:` (`tab-3:scan`), and the
core drops the reads of a tab that closes. The window starts a page's read
with what the user chose (the pattern, the type, **Scan more**), keeps the results it is given and draws them: it
builds no request and reads no reply. Built for `key.scan` first, then for each area of M43. Rejected: the state of
every page in the app's state (the reducer and its mirror would grow by every page); the whole page in each result
(what crosses the bridge would grow with the square of the rows). The cost: a channel and a command of the bridge, two
fields of an intent and a kind of feature, in the runner, both transports of the bridge and the fakes of the tests.
*Decided by the author on 2026-11-28 (Q154).*

## D85 — What of Mongoster 0.11.0 to 0.12.0 comes to Datardo

Mongoster 0.11.0, 0.11.1 and 0.12.0 came after M37 to M42 were planned, and M44 to M49 bring what they added, adapted
to Datardo. First the fixes of its security analysis that Datardo needs too, several of them in code Datardo ported
(M44): the credentials of a connection string kept out of errors, default names and exports whatever the password
holds; the MCP server refusing the oplog and JavaScript run on the server, bounding `open_search`, giving up a
`watch_changes` that does not open, and with `datardo.mcp.readData` off showing no `$` value; the notes of the import
list on how a connection signs in and on key files of another machine; `NumberLong` in generated code; `profile` and
`validate` refused by a read-only playground; field names such as `__proto__` in the history the window rebuilds. Then,
after the window is rethought (M45, M46), the options of a query (M47): **Cancel** for every query, the time limit for
every query with `0` for none, collation and hint, **Project visible columns**, and a drop on Project that no longer
runs the query. Then the playground waiting inside callbacks and plain functions (M48,
[D87](#d87--the-playgrounds-scripts-are-rewritten-with-babel)). Then **Cut**, **Copy**, **Paste** and dragging, with
**Rename database…** (M49): databases, collections, views and GridFS buckets in the tree, onto another connection
through the connection island; connections between the folders of Home, where Datardo keeps them (it has no tree of
connections); copies and moves published for redis-oplog
([D86](#d86--copies-and-moves-of-collections-are-published-for-redis-oplog)). Not ported, since Datardo has no such
part: Electron 45 (0.11.1), the optional modules of Node, a port of the MCP server handed between windows, the saved
queries folder of a workspace, and a tab loading the window's address. Already in Datardo: no keychain on Linux
without a keyring (D26), and a CSV header or an imported field named `__proto__`, which Rust reads as any other name.
*Decided by the author on 2026-11-29.*

## D86 — Copies and moves of collections are published for redis-oplog

The documents that **Copy collection to…**, **Paste** and a drop write, and those a move writes to another connection,
are published for redis-oplog like the other writes of [D55](#d55--the-writes-published-for-redis-oplog-are-those-whose-plan-says-so),
as Mongoster 0.12.0 does: a Meteor app sees them at once. A move on the same connection (`renameCollection`) writes no
document and publishes nothing. This replaces D55 for copying a collection only; the other writes D55 leaves out stay
out. Rejected: keeping copies out (a Meteor app sees the copied documents only when it reads them again).
*Decided by the author on 2026-11-29, for M49.*

## D87 — The playground's scripts are rewritten with Babel

A playground's script is parsed with `@babel/parser`, changed as a tree and written back with `@babel/generator`,
every statement on its line, as Mongoster 0.11.0 does (its D23): a function of the script that is not `async` waits for
the database by itself, and so do the callbacks of `forEach`, `map`, `filter`, `find`, `some`, `every`, `flatMap` and
`reduce`, one element after the other, and a cursor's `map`; where nothing can wait (a getter, a setter, a constructor,
a generator, a class field, the function given to `sort` or `replace`) an error names the call. The three packages
`@babel/parser`, `@babel/generator` and `@babel/types` (MIT) join the list of D22 and are bundled into the script of
QuickJS (D78), in place of `acorn`, which leaves the list when nothing else imports it. Rejected: staying on text
inserted at the offsets of `acorn`'s nodes (each form of function its own case), and every function `async` (breaks the
comparator of a `sort`). The cost: a larger script for QuickJS to load at each run, and a call of a function that makes
calls costs more.
*Decided by the author on 2026-11-29, for M48.*

## D88 — Controls of Datardo's own, drawn from the tokens

Every control of the window is a component of `src/ui/components`, drawn by Datardo from the tokens: the button in
its three weights (D65), the icon button, the checkbox, the radio group, the switch, the select, the field of text and
of numbers, the segmented control, the menu button, the tooltip and the badge, each with its states (hovered, pressed,
focused, disabled, read-only, invalid) and the same look in WebKit and Chromium. No page draws a native `<input
type="checkbox">`, `type="radio"` or `<select>` of its own, nor styles a control in its own module: the browser's
controls took the look of the system (in WebKitGTK, a checkbox drawn as an oval), and 56 modules each styled their
own. The kit keeps the Radix Primitives already in the window for menus, dialogs and tooltips, and adds no package. Its
look comes from the sketches of [D89](#d89--the-window-is-rethought-from-new-sketches-before-it-is-rebuilt). This
completes D3 (styles from tokens, no component library with its own look). Rejected: the Radix primitives of the
checkbox, the radio group, the switch and the select (a package each, for behavior that is short to write).
*Decided by the author on 2026-11-29, for M45.*

## D89 — The window is rethought from new sketches before it is rebuilt

The author found the window short of what was asked: checkboxes drawn as ovals, tabs whose groups cannot be told
apart, and much else. Before M45 and M46 are written in full, the main screens are drawn again on the canvas of the UI
sketches, in two or three variants each: the kit of controls, the tab strip with its groups, a collection tab with its
query bar, the connection form and a dialog, Home and the connection island. The author picks; the milestones then
say what changes, card by card, and their exit criteria compare the window with the chosen sketch. What was seen on
2026-11-29, in Chromium at 1440 × 900, is where it starts: the name of a group stands alone in the strip, with no
frame or color around its tabs, and a page such as Settings sits between Home and a group; Sort, Project, Skip and
Limit are fields without a label whose placeholders are cut; the filter wraps; many small buttons with icons only;
**Which engine?** said twice in the dialog that adds a connection; the path of the connection form reads
**Connection-form**; the connection island holds a lone `⋯` in an empty band. Rejected: rebuilding the pages from
that list alone, without sketches (the author judges a look, not a list).
*Decided by the author on 2026-11-29. The sketches chosen are in
[D90](#d90--the-sketches-chosen-for-m45-and-m46).*

## D90 — The sketches chosen for M45 and M46

From the sketches of D89, on the page **Rethink, November 2026** of the canvas of the UI sketches, the author chose the
first variant of each row:

- **The kit, outlined** (M45): controls 28 px high with a radius of 6 px; buttons in three weights (filled in the
  accent, outlined, plain) and the danger one outlined in the error color; a checkbox of 16 px with a radius of 4 px, a
  border of 1.5 px at 3:1, filled in the accent with its mark when on, and a dash for a part; a round radio with a dot;
  a switch of 30 × 18 px; the label of a field always above it, its message under it; a select and its menu drawn by
  Datardo, with the chosen entry ticked; a segmented control on a dark well; round badges; a light tooltip with its
  key.
- **The tabs in capsules** (M46): each group a capsule tinted in its connection's color, framed in it, opened by a chip
  with the connection's dot, its name, **read-only** when it is one, and the sign that collapses it; a collapsed group
  is its chip with the number of its tabs. The tabs of the app (Home, Settings and the others) are icons at the start
  of the strip, apart from the groups.
- **The query bar of labeled fields** (M46, and M47 for its options): the mode as a segmented control, **Filter** with
  its label over the whole width with **Find** and **Reset**, then **Sort**, **Project**, **Skip** and **Limit** each
  with its label in a second row, and the tools after them, each with its name.
- **The form in sections** (M46): an index of the sections at the left that marks the one in sight, the engine chosen
  in the form among two cards, and a footer that stays in sight with the result of the test and the buttons.
- **Home and a compact connection island** (M46): the island one row (the dot, the name over the state, then Refresh,
  Switch connection and `⋯`); **Jump back in** a row of chips.

The dialogs take the kit and keep their behavior (`nav.dialog`): the variant drawn for them was the second form's,
which was not chosen. Rejected: the filled and the compact kits, the tabs in two rows and in bands, the query bar of
chips and of one line, the form in tabs.
*Decided by the author on 2026-11-29, for M45 and M46.*

## D91 — The inspector island is shown while something is selected

The inspector island is shown only while the page of the active tab has something selected, or its Formatting view is
chosen; with nothing selected it is not shown and the main island takes its room (`nav.inspector`). Seen beside the
boards of D90 at 1,440 × 900, the explorer (280 px) and an inspector reading **Nothing selected** (360 px) left the
main island 728 px wide: the tabs were narrowed to 96 px and the tools of the query bar fell to a row of their own,
where the boards, drawn with the main island alone, keep both. Without the empty inspector the main island is
1,096 px wide. **Hide inspector** still keeps the user's choice: hidden, a selection does not show it. Rejected: an
inspector closed below a width of the window (a selection would not show it), narrower islands (the main island
reaches about 850 px, still under the 1,000 px the query bar needs for one row), and leaving it as it was.
*Decided by the author on 2026-12-04, for M46.*

## D92 — Datardo's icon is a D in three bands of its teal

Datardo's icon is a D in three bands, from light to dark, of the accent of the dark theme (`#a8ebdc`, `#4fd1b5`,
`#2fa88e`), on the dark ground of a rounded square, as Agentardo's: `core/app/icons/icon.svg`, from which
`npx tauri icon` makes the files the application ships; the tray draws the same D without its square
(`core/app/src/tray.rs`). The bands say that one client opens several kinds of database without naming any: they stay
three when PostgreSQL or another engine comes, and they do not give each engine a color, because green, red and blue
are the colors of MongoDB's, Redis's and PostgreSQL's marks. Rejected, among about forty sketches: a dart (the name
read as *dardo*), a snail or a turtle (the name read as *tardo*), braces or a key in a cylinder (MongoDB and Redis
only), a cylinder cut like a cake, and every version with one color per engine. *Decided by the author on 2026-12-11.*

## Open questions

- **Q1** — *Answered on 2026-11-18 by [D7](#d7--home-is-the-first-page)*: the last active tab when tabs are restored,
  Home otherwise.
- **Q2** — *Answered on 2026-11-18 by
  [D44](#d44--datardo-says-when-a-newer-version-exists-and-installs-nothing-by-itself)*: Datardo says that a newer
  version exists, and the user installs it.
- **Q3** — *Answered on 2026-11-18 by [D45](#d45--the-installers-are-not-signed)*: not signed for now.
- **Q4** — *Answered on 2026-11-19 by [D55](#d55--the-writes-published-for-redis-oplog-are-those-whose-plan-says-so)*,
  unless the author decides otherwise: the README's list is not published, every other plan that says so is.
- **Q5** — *Answered on 2026-11-18 by [D46](#d46--a-public-repository-the-mit-license-reports-through-github)*:
  public, MIT, reports through GitHub's private vulnerability reporting.
- **Q6** — Redis Cluster and Sentinel: in which order after the first release, and whether values of module types
  (RedisJSON first) come before them.
- **Q7** — A second main island beside the first (two tabs side by side), which the layout leaves room for.
- **Q8** — Projects with environments (the same database on Local, Staging and Production, switched in one place), of
  which only **Open on another connection** exists.
- **Q9** — Letting the user change the keys of commands.
- **Q10** — Scheduled tasks for Redis (an export of keys at set times). A stored task already carries its engine
  (`task.edit`).

Raised while the catalog was written; each names the cards that hold the current answer.

- **Q11** — Is every *(Datardo's choice)* number acceptable? They are listed in
  [features/settings.md](features/settings.md#numbers-that-are-datardos-own) and tuned by the performance suite
  (RS5).
- **Q12** — *Answered on 2026-11-18 by
  [D39](#d39--an-empty-filter-that-cannot-be-undone-asks-for-the-collections-name)*: the collection's name is typed
  when the filter is empty and the write cannot be undone, and for `$out` onto a collection that exists.
- **Q13** — *Answered on 2026-11-18 by [D40](#d40--the-playground-asks-before-it-drops) and
  [D51](#d51--one-playground-at-a-time-and-console-replies-as-the-server-sends-them)*: the playground asks before it
  drops; one runs at a time, with no memory limit.
- **Q14** — *Answered on 2026-11-19 by
  [D58](#d58--the-undo-of-a-key-keeps-its-whole-dump-and-gives-back-the-time-it-had-left)*, unless the author decides
  otherwise: the whole key is dumped, its size is not asked first, and undoing gives back the time it had left.
  (`undo.record`, `undo.revert-plan`, `undo.details`, `value.edit-field`).
- **Q15** — Writes to one element of a list compare and then write in two commands; should they be one script that
  does both at once? (`value.edit-element`, `value.remove-elements`, `value.add-field`, `key.new`).
  *Built in M14 without a script, until the author decides*: the writes of strings and hashes read what they compare
  (`TYPE`, then `GET`, `HGET`, `HEXISTS`, `HPTTL` through `value.check`) and write in a second request, the steps of
  one write in `MULTI` … `EXEC` when there are several; a client that changes the value between the two is not seen.
  No `EVAL` is sent, so nothing depends on scripts being allowed on the server.
- **Q16** — With no keychain, secrets live in memory and connecting at the next start asks again. Or should saving a
  connection be refused there? (`connection.secrets`, `connection.connect`).
- **Q17** — The connection form replaces Mongoster's quick add; **Save** does not try the connection, **Save and
  connect** does. Names of connections may repeat. **Copy connection string** copies the password. There is no way
  to forget a known host. (`connection.save`, `connection.copy-string`, `connection.trust-host-key`).
- **Q18** — *Answered on 2026-11-19 by
  [D54](#d54--connections-are-exported-in-datardos-format-mongosters-files-are-still-read)*: exported in Datardo's
  format; Mongoster's files are still read, and a Redis address in one adds or links a Redis connection.
- **Q19** — Switching to a connection with no tab opens its Overview. At start only the restored active tab connects.
  One collection tab for each collection, one console tab for each connection. (`nav.current-connection`,
  `tab.restore`, `tab.same-target`).
- **Q20** — The keys chosen for commands, their macOS column, and the prefixes of Go to (`palette.commands`,
  `palette.sources`); `Ctrl+F` focuses the filter of the place that has the focus (`table.navigate`, `tree.filter`).
- **Q21** — *Answered on 2026-11-18 by [D48](#d48--the-repository-is-githubcomriccardoflpdatardo)*:
  `https://github.com/riccardoflp/datardo`.
- **Q22** — A file given to a second start is ignored: should a playground file open in a tab? On a Linux desktop
  without a tray a hidden window has no icon. The smallest window is 640 × 400. (`window.single-instance`,
  `window.tray`, `window.frame`).
- **Q23** — *Answered on 2026-11-19 by
  [D53](#d53--the-tree-counts-estimates-and-a-redis-database-opens-on-its-name-and-expands-on-its-arrow)*: The tree: an
  estimated count beside each collection; a click on a Redis database opens its keys tab and only the arrow expands
  it; databases without keys are folded under one line; a prefix with one key is not a namespace. (`tree.count`,
  `tree.redis`, `tree.namespaces`).
- **Q24** — *Answered on 2026-11-19 by
  [D56](#d56--skip-and-limit-are-fields-of-the-bar-an-empty-filter-shows-an-estimate-and-the-time-limit-is-a-setting)*:
  Skip and Limit are fields of the query bar and paging happens inside their result. An empty filter shows
  the estimated count, marked by a tooltip. The time limit of a query is a setting. Cells show mongosh text with its
  quotes, where the sketch shows plain text. (`query.bar`, `query.count`, `query.run`, `table.cell-text`).
- **Q25** — *Answered on 2026-11-19 by
  [D57](#d57--a-change-of-what-a-tab-shows-is-a-derivation-one-datardo-remembers-is-an-operation-with-an-app-step)*:
  Changes to what a tab shows (sorting from a header, switching mode, expanding a column) are written as
  Derivations in the query and table areas and as Operations with an app step in the aggregate area. One convention?
  (`table.sort`, `aggregate.sort-column`).
- **Q26** — *Schema and Explain answered on 2026-11-21 by
  [D62](#d62--schema-and-explain-read-again-each-time-they-are-shown-and-schema-analyzes-the-find-filter-in-aggregate)*,
  unless the author decides otherwise; Chart answered on 2026-11-21 by
  [D63](#d63--the-chart-section-draws-again-each-time-it-is-shown-once-its-first-field-is-chosen), unless the
  author decides otherwise. Schema, Chart and Explain read from the server each time their
  section is shown; Schema analyzes the filter's documents also in Aggregate; a chart needs MongoDB 5.0 for histograms
  and dates by unit. (`schema.sample`, `chart.draw`, `explain.run`).
- **Q27** — Saved query files keep Mongoster's format with no version; the queries folder is the folder itself;
  **Reveal file** replaces Open File. (`saved-query.file-format`, `saved-query.choose-folder`).
- **Q28** — No notification after an edit in a cell or a save of a document tab, as in Mongoster, or one with
  **Undo**? Should a time series collection hide editing? (`document.inline-edit`, `document.save`, `table.show`).
- **Q29** — Watch changes: a restored tab comes back stopped; the filter takes a list of stages, not only a `$match`;
  the type toggles hide lines without narrowing the stream; the resume token is not kept across starts; the buttons
  keep **Copy event**. The document history's bounds stay constants. (`watch.show`, `watch.pipeline`, `watch.resume`,
  `history.read-writes`).
- **Q30** — *Answered on 2026-11-21 by
  [D64](#d64--an-index-a-slow-query-suggests-the-profiler-turned-on-and-read-only-as-each-card-says)*, unless the
  author decides otherwise: each page keeps its own control, as its card says. Creating the index a slow query
  suggests: the advisor opens the index dialog filled in, the Monitor page
  has an operation of its own. The advisor's **Turn on** for the profiler overlaps the Monitor's control. On a
  read-only connection some pages hide the buttons that write and one disables them with a text. One rule for each.
  (`advisor.show`, `monitor.create-suggested-index`, `advisor.turn-on-profiler`, `monitor.set-profiler`).
- **Q31** — *Answered on 2026-11-18 by
  [D41](#d41--a-new-users-password-passes-through-the-window-once) and
  [D49](#d49--a-changed-password-of-the-connections-own-user-can-be-saved-in-the-connection)*: the one exception to
  R14.3; the new password of the connection's own user can be saved in the connection.
- **Q32** — *Answered on 2026-11-18 by
  [D42](#d42--a-gridfs-file-opens-in-the-systems-program-for-a-list-of-extensions) and
  [D50](#d50--a-gridfs-file-is-replaced-after-the-new-one-is-uploaded)*: **Open** stays for a list of extensions;
  replacing uploads first.
- **Q33** — *Answered on 2026-11-18 by [D43](#d43--the-consoles-history-is-kept-on-disk) and
  [D51](#d51--one-playground-at-a-time-and-console-replies-as-the-server-sends-them)*: the history is on disk;
  replies are shown as the server sends them.
- **Q34** — Pub/Sub: one row for the messages of one redis-oplog event; 10,000 messages kept where Watch changes
  keeps 1,000; an empty channel prefix follows every message of the server. The Server page shows the configuration
  without changing it, and says *master* and *replica*. (`pubsub.event-rows`, `pubsub.keep`, `pubsub.follow-oplog`,
  `server.config`, `server.replication`).
- **Q35** — MCP: with `datardo.mcp.readData` off, names of Redis keys are still returned, as structure; the tools
  about Datardo's writes are named `datardo_writes` and `datardo_write_details`; `redis_oplog_status` keeps its name;
  the JSON field named after read-only keeps Mongoster's spelling in what an assistant receives. (`mcp.read-data`,
  `mcp.debugging-tools`, `mcp.data-model-tools`).
- **Q36** — Comparisons read the documents to copy before the confirmation, so that the plan shown is the plan run;
  with very many differences that is a large read before asking. Search has no time limit, only **Stop**. The
  interface says *relations* where the glossary says reference for one kind of them. (`compare.make-like`,
  `search.scan`, `relation.diagram`).
- **Q37** — Scheduled tasks: retention deletes old outputs without a confirmation, as in Mongoster. Confirm once when
  a task that keeps a number of outputs is saved? (`task.retention`).
- **Q38** — The texts that are new in Datardo (where Mongoster had none, or where its words named VS Code) need a
  reading by the author: each card marks them in **Ported from**.
- **Q39** — Scheduled tasks need facts of the disk (the folder exists, which names are taken, what is at each
  output path) that no Read card gives; the main process passes them as answers. Should a Read card of the task area
  exist? Neither **Reveal** in a notification nor the output link on the page has a feature to show a file in the
  file manager. The place of **Keep running in the tray** on the Settings page is on no card. The field names of
  `tasks/tasks.json` and `tasks/<id>.json` are not yet in [data.md](data.md). (`task.run`, `task.retention`,
  `task.notify`, `task.tray`).
- **Q40** — *In part built in M24 as Q127 describes*: the picture is saved through the system's dialog, and
  **Copied to the clipboard** is a line of the status line; the **Code** button still carries no element. Chart and
  Code: the **Code** button of the Chart section has no place on the card, so it carries no
  element; the message of a stage that cannot be read in the Chart section is not on the card; saving the picture
  needs a question that chooses a file, which the questions do not have yet (a text field stands in for it); is
  **Copied to the clipboard** a notification or a line of the status line? (`codegen.show`, `chart.draw`,
  `chart.save-picture`, `codegen.copy`).
- **Q41** — The Redis console: the confirmation of `EXEC` lists the queued commands as steps that run nothing, so
  that the dangerous one is shown; is there a better form? The fallback of `HELLO` matches the errors `NOPROTO` and
  `ERR unknown command` by their start. What the server says of a command's flags is remembered with the runner's
  remembered reads, per connection and per opening, not in the console's own state. The count of keys shown in a
  confirmation (`DBSIZE`, or `INFO keyspace` for `FLUSHALL`) is a read with no card. (`console.run`,
  `console.connect`, `console.command-flags`, `console.classify`).
- **Q42** — The pipeline editor: the names of collections that exist come from the read of Go to, not from
  `manage.read-options`; a read that fails (the count of a run, the check of an output collection) fails the whole
  read today, where the cards want the total left unknown or the collection taken as existing; the editor kept in a
  tab is a stored shape of its own; running while one stage is shown starts the run again after setting the pipeline,
  because a read cannot change the tab; the commands that move a stage need the stage that has the focus.
  (`aggregate.run`, `aggregate.write-output`, `aggregate.save-as-view`, `aggregate.move-stage`).
- **Q43** — Redis values: `value.check` also sends the reads that compare a value before a write (from a fixed list
  of commands that read), where the card names only `TYPE`; the text of a step cuts a long argument as `value.quote`
  does (over 256 bytes, 64 shown) while the runner cuts at 200 characters; a stream ID not greater than the last is
  left to the server's error, with no code; **Copy as command** writes one line per key, without the batches of
  `key.export-text`; the shape that tells the undo history what a write keeps is to settle with M11. (`value.check`,
  `value.quote`, `value.add-entry`, `value.copy`).
- **Q44** — Redis keys: an import that stops at a refused line and removes its key needs "instead, then stop",
  which the failure rules of D31 do not have; `key.new` asks one fixed form, since a question cannot show fields by
  type; `key.export` scans the pattern before the file dialog, so "nothing to export" comes first; the texts of a
  pattern keep the backticks of the card; the **Pin** of the row menu and the **Connect** of the keys page carry no
  element, since `nav.pin` and `connection.connect` do not list those places; `MULTI` and `EXEC` as separate steps
  need the runner to keep one client for the tab. (`key.import`, `key.new`, `key.export`, `key.show`).
- **Q45** — The query bar and the table: some buttons stand on places their cards do not list (**Explain** and
  **Code** in the table's toolbar, **Run again** and **Reconnect** in the empty state, **Cancel** in the query bar),
  so they carry the nearest listed place; in YAML `y` and `n` are written without quotes, as the card's example
  needs; a UUID of subtype 3 is written as `BinData`, and an `ISODate` without an offset is read as UTC; the button of
  the columns counts the hidden columns of the page shown; **Export** in the row menu needs every selected document to
  have an `_id`; **Watch** is not offered on a view. (`table.show`, `query.bar`, `table.copy-as`, `query.parse`,
  `table.columns`, `table.row-menu`).
- **Q46** — The Redis Server page: the share of memory is rounded up (the card's 97.49% reads 98%); times show their
  two largest units and drop a second unit of 0; the first click on Age, Idle, Subscriptions or Memory sorts the
  largest first; with the Memory section chosen, `INFO keyspace` is read too, to fill the Database menu; the notice of
  a client disconnected needs an After that depends on the reply of its step, which plans do not have.
  (`server.memory`, `server.clients`, `server.kill-client`).
- **Q47** — Documents: no notification follows an inline edit or a save; `7.0` typed in a Long field stays a Long;
  the document tab, the inspector's text and **Duplicate** write one field per line at every depth, as Mongoster did;
  text that cannot be read asks the question again with the reader's message, with no refusal code;
  `document.update-selected` uses the refusal codes of `document.update-many`; writes have 30 seconds for one
  document and 600 for many; the messages that depend on a write's result need the runner to give a plan the replies
  of its steps. (`document.inline-edit`, `document.save`, `document.update-selected`, `document.delete`).
- **Q48** — Saved queries: `..` as a folder name becomes `_`, as the rule says, where an acceptance line says `._`;
  the fields of a query file Datardo does not know are not kept on rewrite, as `saved-query.parse-file` says, where
  [data.md](data.md) says they are; saving over a folder query of the same name with no connection replaces it in
  place; moving to my queries replaces one of the same name without asking; choosing the folder needs a question
  that opens the system's folder dialog. (`saved-query.file-path`, `saved-query.parse-file`, `saved-query.save`,
  `saved-query.move`, `saved-query.choose-folder`).
- **Q49** — The undo history: the fingerprints and BSON sizes of what a write keeps are computed by the main
  process, since features cannot hash or serialize BSON; the record is made in two calls, before the steps and after
  them; a read-only connection counts as one whose history is off; **Undo all** or **unchanged only** is one choice
  with the button **Undo**; operations whose file is missing are dropped at start; the writes that are not published
  to redis-oplog are those of Mongoster's list, and each plan's `publishes` decides (Q4); a document whose fields were
  only reordered shows no changed field. (`undo.record`, `undo.note`, `undo.revert`, `undo.limits`, `oplog.publish`,
  `undo.details`).
- **Q50** — Pub/Sub: subscribing while not connected only adds the names, which reconnecting subscribes to; the
  channels are three reads, so that a refusal of one leaves the others; the filter searches messages as they are
  shown; **Export** writes only the messages listed, not those held by a pause, and a gap as a record of its own;
  **Copy as PUBLISH command** is never cut; several texts are new (the subscribe form, **Subscribe again**, **Show
  every message**, **Filter channels**); the notice of a publish needs the reply of its step. (`pubsub.subscribe`,
  `pubsub.channels`, `pubsub.filter`, `pubsub.export`, `pubsub.copy`, `pubsub.publish`).
- **Q51** — Playgrounds: one run at a time across every tab, with no memory limit in the pure code (a process that
  dies reads "may have run out of memory"); a file not seen before opens on the current MongoDB connection and the
  active tab's database, else `test`; a lazy aggregate cursor with `$out` or `$merge` is refused when it is read;
  saving a saved file with no change does nothing; the engine needs sessions, transactions, cursors kept by id and
  more methods of a collection for the playground process. (`playground.run`, `playground.open-file`,
  `playground.save`, `playground.runtime`).
- **Q52** — Schema and Explain: MongoDB 8.2 runs `$group` inside the query engine, so `$match`, `$group`, `$sort`
  lists only `$sort` after the query, where `explain.show` expects `$group` and `$sort`; the time limit of an explain
  is the command's own `maxTimeMS`, since 8.2 ignores one inside the explained command; a Long in the statistics of
  an explain is left out; `NumberLong(1200)` and `Long("1200")` are both written today and must agree; **Create…**,
  **Validation rules…**, **Expand all** and **Collapse all** have no place on their cards. (`explain.show`,
  `explain.run`, `explain.raw`, `schema.show`).
- **Q53** — Export, import and backup: generated and imported ObjectIds come from the time and a salt, so that plans
  stay pure; the seed of generated data is the one typed, else one drawn by the runner; a restore is undone collection
  by collection; dropping the destination or existing collections cannot be undone; the last folder used is not
  remembered; [data.md](data.md) is left as it is, since archives and exported files are the formats of mongodump and
  mongoexport, not files of Datardo. (`transfer.generate`, `transfer.import`, `backup.restore`,
  `transfer.copy-collection`).
- **Q54** — The document history and Watch changes: **Pause**, **Stop** and **Clear** are steps of the application,
  since the page's state changes only through a step, where the cards say "no step"; the whole deployment is watched
  as `admin` with no collection; Go to **Watch changes** on a view's tab watches its database; an error shows the
  state **Stopped**, a fifth state; most writes show as retryable, since drivers retry by default; **Open document**
  in the history's toolbar has no place on `document.open`. (`watch.pause`, `watch.stream`, `watch.show`,
  `history.show`).
- **Q55** — Connections organized: a name already taken on import is one pick-one list (**Skip**, **Replace**,
  **Keep both**) with the button **Import**, since a question has one button; the copy notice closes after the
  runner's 6 seconds, not 4; the host key is confirmed inside the connect action, and a reconnection, a scheduled
  task or an MCP tool never asks; the reads of import and export can be started by the window, so it can read the
  clipboard through `connection.import:source`, which the bridge cannot yet tell apart from a read of its own;
  renaming a folder does not keep it collapsed on Home; copying a connection whose string is missing is an error, not
  nothing. (`connection.import`, `connection.copy-string`, `connection.trust-host-key`, `connection.rename-folder`).
- **Q56** — The tree: places no card lists (**Create database…**, **Open GridFS bucket**, **Open console**, the
  hover buttons, **Collapse all**) use the tree's own; tree.md names `manage.edit-view` and `manage.edit-validation`
  where the cards are `manage.definition` and `manage.validation`; the limits are Datardo's (10 seconds for the lists,
  10,000 collections, 5 seconds a count and a `SCAN`, 200 namespaces then "<n> more namespaces"); the rows are not
  virtualized; **Move up** and **Move down** of a pin are a drag and `Alt+Up`/`Alt+Down`, since the pinned item's menu
  has only **Open** and **Unpin**. (`tree.mongodb`, `tree.redis`, `tree.namespaces`, `tree.pinned`, `nav.pin`).
- **Q57** — Collections, fields and indexes: the options of a collection are kept as canonical Extended JSON, so
  that their types survive; the 63-byte limit of a database name is checked when the form is answered; Go to on the
  wrong kind of tab asks to pick instead of refusing; the references found for a database are not forgotten until
  relations exist; notices after a field change count what was planned, not what was modified. (`manage.read-options`,
  `manage.create-database`, `manage.definition`, `manage.drop-database`, `field.rename`).
- **Q58** — *Proposed, to be decided by the author before M11 is built.* Many cards say what follows a write from
  the server's reply ("Deleted 2 of 3 documents; the others were already gone", the `_id` an insert was given, "2
  clients received it", the key that was not there any more), but a plan's **After** is fixed before its steps run.
  The proposal: an Operation may also export `afterReplies(context, answers, replies)`, pure, which the runner calls
  with the replies of the plan's engine steps, in order, once they have all run; it returns the **After** that
  replaces the plan's own, or a refusal shown as a warning. The pure cores of documents, keys, values, the Server page,
  Pub/Sub and indexes already export it (some as `afterReply` of one reply). Rejected so far: an **After** that names
  a field of a reply (a small language of its own), and a second plan started after the first (a confirmation per
  write). It changes [the feature contract](feature-contract.md) and the runner. (`runner.run`, `document.delete`,
  `key.delete`, `pubsub.publish`, `server.kill-client`).
- **Q59** — Users and GridFS: **Copy password** carries the generated password in the button of the notification, so
  it stays in the window's state until the notification closes, where a handle held by the main process would be
  safer (T21); the step text writes `db.getCollection("fs.files")` where the cards write `db.fs.files`; the folder of
  an opened GridFS copy is named from the whole key when it is short, else a part of it and a digest, so that two
  files with one name never share it; the old revisions replaced by an upload are read before the plan; each uploaded
  file is a group of its own; user commands and bucket requests have 30 seconds. (`user.generate-password`,
  `gridfs.drop-bucket`, `gridfs.open`, `gridfs.upload`).
- **Q60** — Search, relations, comparisons and structures: a search in Contains mode uses the `u` flag; a boolean
  matches only as a whole value; a reference that leads nowhere plans nothing; the documents to copy are read before
  the confirmation; rule 7 of `structure.steps` is followed where its example disagrees on `{ name: "status_1" }`;
  search indexes are taken as unsupported on the codes 31082, 59, 115, 40324 and 6047401; reads of several requests
  are written in two styles, to make one. (`search.match`, `relation.follow`, `compare.make-like`, `structure.steps`,
  `structure.read`).
- **Q61** — The MCP server: the protocol (JSON-RPC 2.0 over Streamable HTTP, without SSE or sessions) is written by
  hand, with no SDK; a tool that fails answers an error result, not a refusal; the data tools write
  `NumberDecimal("9.99")` as the query bar does, where the card writes `Decimal128("9.99")`; the setup dialog's button
  is **Choose**; turning the server off and the default port are written as no value; the times of `write_history`
  keep their milliseconds, so that writes in one second stay in order; watching needs a `watch` method of the engine
  that keeps its session. (`mcp.protocol`, `mcp.data-tools`, `mcp.setup`, `mcp.change-port`, `mcp.debugging-tools`).
- **Q62** — The Monitor page and the Index advisor: the line of slow queries counts every operation read, not those
  the filter keeps; a group gets **An index could help** when it has a suggestion; with the server's log, or with no
  database chosen, slow queries are read with `profile -1` on `admin` and `getLog`; reading the replica set or the
  balancer again 1 or 1.5 seconds after a change needs an **After** that waits, which there is not; reads of several
  steps (databases then their statistics, `hello` then the replica set) need the runner to chain them; changing the
  balancer is refused on a connection that is not a mongos; turning on the profiler from the advisor reads the
  threshold first. (`monitor.slow-queries`, `monitor.read-slow-queries`, `monitor.step-down`, `monitor.set-balancer`,
  `monitor.read-database-stats`, `advisor.turn-on-profiler`).
- **Q63** — The engine: a MongoDB request may name the session it runs in (`MongoRequest.session`), for the
  sessions and transactions of playgrounds (Q51); cursors, change streams and sessions are kept by the engine by id,
  at most 100 for each client, all closed with it; errors carry their code, its name and its labels as plain values,
  so that a feature can tell code 40573 or `TransientTransactionError`. (`playground.sessions`, `watch.stream`,
  `playground.runtime`).
- **Q64** — The undo history as built in M11: the confirmation of an undo is titled by its plan, **Undo: \<title\>**,
  where the card of `undo.revert` writes **Undo "\<title\>" in \<connection\> › \<database\>.\<collection\>?**, since a
  confirmation's title is its plan's; the read of an undo connects first a connection that is not connected, the
  details of a row do not; the row of the Undo history page expands from a button on its operation (a click on the
  row still does), since a table row cannot carry `aria-expanded`; before a write by filter, `oplog.publish` reads
  the matching `_id`s itself rather than taking those `undo.record` keeps; an operation file written for an operation
  that the index then cannot take (a newer index) stays until the index can be written again.
  (`undo.revert`, `undo.details`, `undo.show`, `oplog.publish`, `undo.record`).
- **Q65** — The keys tab as built in M13: the tabs of one connection share its client, which sends `SELECT` when a
  request names another database than the last, where `key.switch-database` says each tab has a client of its own
  that sends `SELECT` once; the requests of one read (`key.details`, `key.inspect`) are sent one after the other, not
  as one pipeline; the messages that depend on a reply (`RENAMENX` answering 0, an `UNLINK` or `PERSIST` that changed
  nothing, *Deleted 35 of 37 keys*) wait for Q58, their pure `afterReply` being tested alone; the notification of an
  export is sent by its writer, which knows how many keys it wrote and whether a stream had consumer groups, and has no
  **Show in folder**, since no feature shows a file in the file manager (Q39); the progress of an export, and of the
  scan to the end that `key.delete-by-pattern` and `key.export` start, is the work in progress and its **Cancel**, not
  a text of the status line; the delete by pattern that is not recorded is an action of the main process, which scans
  again and unlinks what each reply gives, since a plan cannot scan; after a rename the table scans again, so the row
  does not keep its place; a click on a database of the tree carries `key.switch-database@tree` while the active tab shows the keys of
  another database of the same connection, and `key.show@tree` otherwise; a click on a pinned key carries
  `key.open@tree` where the other pinned items carry `tree.pinned@tree`; in the menu of the database of the path, the
  present database starts `key.show@scope-bar` and the others `key.switch-database@scope-bar`, and **Switch
  database…** in Go to lists the databases the tree read last, which the window adds to the command; the keys of the
  table (`Enter`, `F2`, `Delete`, `Ctrl+C`, a click on a header) start their features from the grid, which carries
  their identifiers in one attribute; an import reads files of at most 512 MB, a number of Datardo's own (Q11).
  (`key.switch-database`, `key.details`, `key.rename`, `key.export`, `key.delete-by-pattern`, `key.show`, `key.open`,
  `key.import`).
- **Q66** — The pipeline editor as built in M19: the cards of the aggregate area quote the parser's messages as JSON5
  words them (*JSON5: invalid end of input at 1:11*), where `query.parse` words them its own way, so the area keeps
  its own reader of mongosh syntax (`src/features/aggregate/mongosh`), which other areas import too, while its
  suggestions are those of `query.autocomplete`; a start in the **After** of a plan gives its result to no control,
  so the Operations that change what the table shows (`aggregate.clear`, `aggregate.show-stage`,
  `aggregate.drop-condition`, `aggregate.sort-column`) leave the run of the pipeline to the window that started them,
  and the window starts `aggregate.write-output` itself for a pipeline that writes, to learn whether it was written,
  cancelled or refused; the step of a pipeline is written `db.orders.aggregate([{ … }], …)`, as every step that sends
  an array, where the cards write `[ { … } ]`; **Run** while a stage is shown shows the whole pipeline and runs it;
  a command of the editor from Go to on a tab in Find switches it to Aggregate first, and **Move stage left** or
  **right** acts on the stage whose body has the focus, or on none; after a pipeline that wrote, the status line
  says it through its notification; in Aggregate the total comes with each page and a click on it counts nothing
  more; the number of a stage is named by its tooltip, the number being seen, not said; the marks of a card are
  written as words on it; the lines about **Recent** wait for `saved-query.recent` (M20), and **Explain**, **Code**
  and the Chart section for their milestones. (`aggregate.show`, `aggregate.run`, `aggregate.write-output`,
  `aggregate.clear`, `aggregate.show-stage`, `aggregate.drop-condition`, `aggregate.sort-column`,
  `aggregate.stage-marks`, `aggregate.from-text`).
- **Q67** — Playgrounds as built in M28, the run: Datardo chose the least surprising behavior where the cards are
  silent, to be confirmed. The script runs in a `node:vm` context inside the process of the run, whose environment
  holds only the system's temporary folders: the vm keeps the runtime's names apart, and the boundary of T6 is the
  process, not the vm. `playground.run` returns once the run has started: the run is its own work on the status line,
  so that the runner's queue is free for the questions the run asks (a drop) and for **Stop**. The process is a
  utility process of Electron (`utilityProcess`), started for each run with no memory limit (D51). (`playground.run`,
  `playground.runtime`, `playground.stop`).
- **Q68** — Playgrounds as built in M28, the values: an integral double a script reads stays a double when it is
  written back (`Double`), while a number typed in the script is written as an `Int32` when it is integral, as mongosh
  writes it; `NumberLong`, `NumberDecimal`, dates, `ObjectId` and binary values cross between the process and Datardo
  as canonical Extended JSON. (`playground.runtime`, `playground.results`).
- **Q69** — Playgrounds as built in M28, publishing: for redis-oplog a `bulkWrite` reads, before and after it, the
  documents whose `_id` its operations name or its reply gives; an operation by filter in a bulk write is not
  published. An insert without an `_id` is given one in Datardo before it is sent, so that its `_id` is known.
  (`oplog.playground-writes`, `playground.writes`).
- **Q70** — Playgrounds as built in M28, saving: before the file step, `playground.save` tries the file (opened to
  append, or made then removed in its folder) and refuses with `/save-failed` when it cannot be written; a write that
  fails after that check is reported as failed with the same message. Quitting Datardo does not yet ask about the
  playgrounds with unsaved changes, because `window.quit` asks nothing about tabs yet (its card's question comes with
  `tab.close` in M4); the draft of such a playground is kept, so its text comes back at the next start. A playground
  never saved that comes back with no draft opens with the example script on `test`. (`playground.save`,
  `window.quit`, `tab.restore`).
- **Q71** — Playgrounds as built in M28, the page: the editor's lines are 24 px apart, so that each **Run** button is a
  target of 24 px (R10.5); the text typed goes to the main process 300 ms after the last key, and at once before a
  run, a save or a command of Go to; the list of autocomplete also opens after a `.`; a playground file in **Jump
  back in** opens through `playground.open-file`; the menu of a playground tab ends with **Save as…**; **Cancel** of a
  run on the status line carries `playground.stop@status-line`. `Ctrl+Enter` of a playground is a key of its editor
  (the window's `Ctrl+Enter` is `query.run`'s), and `Ctrl+Shift+Enter` in the editor runs the statement at the caret.
  (`playground.show`, `playground.autocomplete`, `playground.open-file`, `playground.save`, `playground.stop`).
- **Q72** — The documents as built in M12, while the runner gives no Operation its replies (Q58): the notification
  of a write is the one known before it runs, so **Delete**, **Delete the selected rows** and **Delete many** say the
  count confirmed (*Deleted 3 documents from people.*), **Update many** says *Updated orders: 12 matched.* without
  the count modified, an insert of documents without `_id` says *Inserted 1 document into people.*, and the lines
  *Deleted 2 of 3 documents…*, *The value changed again…* and *Document not found…* after a write are not reached
  (their `afterReplies` are written and tested); the tab of a new document becomes the tab of the inserted document
  when its text names the `_id`, and closes otherwise, since the `_id` the server gives is in a reply. Apart from
  Q58: the `_id`s the server gives to inserted documents reach `undo.record` from the replies, so that undoing such an
  insert deletes them; the engine refuses a write that carries a BSON undefined or a date beyond the range of
  JavaScript, with nothing sent, since the driver would write a null or cannot hold the date (an undo of such a
  document fails the same way); a question may carry `about`, plain values for the dialog a feature draws itself
  (the insert dialog, the form of **Update many**); a document tab carries `newDocument` and `view` in the saved
  tabs, optional fields that need no new version; its draft is kept by `tab.restore` started with `{ tab, draft }`,
  and **Save** in the question of `tab.close` starts `document.save` or `document.insert-from-tab` from the main
  process; the editor of a value takes the text the window sends with the start; **Copy as** in a document tab
  starts `table.copy-as` with no place, since no card names a place for it there; a failed insert from the insert
  dialog opens the dialog again from its error notification, with the text and the error; a collection tab always has
  something to inspect, so that the main process, which has no inspection of the window's page, offers
  `nav.toggle-inspector` there; the title of a new document's tab, *people · New document 1*, is never cut.
  (`runner.run`, `nav.toggle-inspector`, `tab.title`, `document.delete`, `document.delete-many`, `document.update-many`, `document.insert`, `document.insert-from-tab`,
  `document.inline-edit`, `document.open`, `undo.record`, `tab.restore`, `tab.close`).
- **Q73** — The Server page as built in M17: `server.slow-log` and `server.show:slow-log` both open the page on its
  Slow log section and both cards title them **Server: Slow log**, but Go to lists no two commands with one title, so
  `server.slow-log` is titled **Slow log**; **Find largest keys** of Go to opens the page on Memory and leaves a
  remembered ask (an `After` of the kind `remember`) that the page follows once, when the databases are known, since a Read cannot
  start a search that runs call after call in the window; the notifications of `server.kill-client` that depend on
  its reply (*Disconnected client 42.*, *Client 42 was already gone.*) wait for Q58, their pure `killNotification`
  being tested alone, and the page reads the clients again once the Operation ran; the page asks `CLIENT ID` with a
  Read of its own, `server.show:client-id`; the section and the choices are kept with the tab by `server.show` with
  `{ section }` or `{ choices }`, an Operation whose app step is `tab.activate`, as D57 says of a change Datardo
  remembers (the choices once they stayed unchanged for 600 ms, and only while the tab is the active tab); a read
  that fails for another reason than a refusal of the server (a connection lost) puts its message in the part's
  error line as the sentence *other*; a second click on **Duration** puts the slow log back in the server's order;
  **Keys per database** and the configuration have rows that can be selected, shown whole in the inspector island,
  while the rows of **Where the overhead goes** cannot; the requests of the largest keys of one reply of `SCAN` are
  sent one after the other, as Q65 says of the keys tab; the search is run in the window, with **Cancel** beside its
  line rather than in the status line. (`server.show`, `server.slow-log`, `server.largest-keys`,
  `server.kill-client`, `server.clients`, `server.config`, `server.overview`).
- **Q74** — The tabs of the Server page keep their choices in `session.json` as `memory.choices`, text by name (at
  most 40, of at most 1,000 characters each). The field is optional and a file without it is read as before, so the
  version of the file is unchanged and no migration is added; the author may prefer a new version with its recorded
  old file (`server.show`, `tab.restore`).
- **Q75** — The values of strings and hashes as built in M14, where the cards say otherwise or say nothing: Go to
  lists `value.copy` as **Copy Redis value**, since `table.copy-value` is already **Copy value** and Go to keeps one
  row a title; the commands of values have no keys of their own: `F5` is the key of **Refresh keys**, which a key tab
  carries out as `value.refresh`, and `Ctrl+S` is the string editor's; the form of **Add field** has **Field as** and
  **Value as** (**Text**, **JSON**, **Hex**) beside its two fields; a refusal closes the form, so *already has a field
  named* is shown as the refusal of the write and not under **Field** with the form open, and the field added is not
  put first and selected: the table is read again in the server's order; a confirmation of a write is titled by the
  name the undo history gives it (**Edit orders:42**), its question in its text, as in M13; closing the question
  **Overwrite** or **Create again** answers the window `cancelled`, so the window, not the feature, says *Not saved:
  the value changed in the database.*; the steps of one write in `MULTI` … `EXEC` are sent on the client the tabs of
  the connection share (Q65), where a request of another tab sent at the same moment could be queued inside the
  transaction; text typed and not saved does not mark the key tab as unsaved, since the window has no way to say so,
  so closing the tab does not ask (D33), while **Refresh** asks through its arguments; an empty string shows *Empty
  string.* with no editor, so it cannot be typed into; the format chosen in the inspector island is the one of the
  column, shared with the table; the compact form does not repeat **Open in a tab**, which is among the key's buttons
  above it; lists, sets, sorted sets and streams show their table read-only with **Load more**, their toolbars coming
  with M15. (`value.copy`, `value.refresh`, `value.save-string`, `value.add-field`, `value.edit-field`,
  `value.rename-field`, `value.remove-fields`, `value.show`).
- **Q76** — The Redis console as built in M16: after a command that writes, the tree and the keys tabs are read
  again even when the server answered with an error, and every time, not at most once a second, since a plan does not
  see the reply (Q58); `SELECT` of the saved database and `CLIENT SETNAME` (for a server without `HELLO`) are steps of
  the main process on the console's own client, since an engine step names the connection's ordinary client; a refusal
  is shown under its line in the output and also as every refusal is (`runner.refuse`); *The console's connection
  closed.* and *Connected again on db6.* are entries of the output that follow no command; a line that cannot be read
  is written in the output by its words, each secret argument `***`; the console's client sends `KEYS`, which the
  ordinary client refuses, since the user typed it after its count was confirmed; a command answered with an error is
  written in the Log as `error in 12 ms: WRONGTYPE`, its code alone, since a reply is never logged (D51); **Copy
  value** and a click on a line take its last string; Go to lists **Copy console reply**, **Copy console value** and
  **Copy console command**, since **Copy value** is the table's; the database menu of the toolbar lists the databases
  the tree island read, and only the console's own database while it has read none; the line of a reply selected for
  the inspector island carries `aria-current`, since a line of the output is not an option.
  (`console.run`, `console.connect`, `console.output`, `console.copy-reply`, `console.show`).
- **Q77** — Go to and the saved queries as built in M20: `palette.sources` lists the saved queries of every saved
  MongoDB connection (its acceptance line finds those of Staging, which is not connected), where
  `saved-query.connection-list` and `saved-query.run` say *the current connection*; Go to lists every one, and a
  query of another connection than the current one reads its connection's name first: *Staging / shop.orders · Me*.
  A row of Go to has no line for the query on one line, and is found by its name and its context (so by its
  collection), not by its description. The window reads `saved-query.connection-list` for each saved MongoDB
  connection when Go to opens and again when its queries change, and hands it the databases and collections its tree
  last read (`args.databases`, which the reply gives back). (`palette.sources`, `saved-query.connection-list`).
- **Q78** — `saved-query.run` as built in M20: the run of the query is the window's, as for `aggregate.clear` (Q66):
  its app step opens or activates the tab and puts the query in the app's state (the event `loaded`
  of the saved-query part, which the main process keeps until it quits); the window then shows it in the query bar
  or the pipeline editor and runs it as the run button does, once the connection is connected. The query builder is
  not filled from a find loaded this way. A recent query is added after a find or a pipeline run from the bar (the
  run button, `Enter`, **Reset**, the mode switch, a loaded query) and after `aggregate.write-output`, not after a
  page turn or **Refresh**, which run the query as last run. (`saved-query.run`, `saved-query.recent`).
- **Q79** — The queries folder dialog as built in M20: the system's folder dialog is a Read of its own,
  `saved-query.choose-folder:dialog`, which the main process answers with the folder or `null`; the question a save
  asks first, which has no field, answers `true` under its key (`Question.key`, `saved-query.choose-folder`), since
  the runner answers a question by its fields. The dialog may create a folder. (`saved-query.choose-folder`,
  `runner.ask`).
- **Q80** — Pins and saved queries as built in M20: a pin of a saved query keeps its place and, for one in the folder,
  the path of its file, for one for me the query itself, as optional fields of a pin of `pins.json`, version 1 (a
  new optional field keeps the version, data.md); a pin follows its query renamed or moved and goes with it deleted,
  through an app step of the same plan (*pin "Paid" in place of "Old" on Local*, *unpin "Paid"
  on Local*), shown only when the query is pinned; the pin of a file that is no longer in the folder is taken away
  when the folder is read again. The **Pin** entry of the **…** menu has no element of its own. (`nav.pin`,
  `saved-query.rename`, `saved-query.move`, `saved-query.delete`, `saved-query.connection-list`).
- **Q81** — The rest of M20: **Save query…**, **Save query in the folder…** and **Clear recent queries** are offered on
  any collection tab, **Choose the queries folder…** when the current connection is a MongoDB connection; a file step
  of the queries folder fails with what failed first (*Could not save the query in the folder:*, *Could not rename
  the query:*, *Could not delete the query:*, *Could not move the query:*) and the system's reason; the warning about
  the files skipped is given once per folder, with **Reveal file** on the first connection that has it; a queries
  folder that does not exist yet is watched once Datardo has written in it; `connection.remove` reads first what the
  data folder keeps of the connection (the read `connection.remove:counts`, which the main process answers).
  (`saved-query.save`, `saved-query.clear-recent`, `saved-query.choose-folder`, `saved-query.read-folder`,
  `connection.remove`).
- **Q82** — Manage collections and fields as built in M21, the reads with no card: the counts of
  `manage.drop-collection` take the names of the indexes from a read of their own,
  `manage.drop-collection:indexes` (`getIndexes`), the sample of `manage.validation` is the read
  `manage.validation:sample` (a `$sample` of 1,000 documents, summed up by `schemaSummary`), and the count of the
  values still not converted after `field.convert-type` is the read `field.convert-type:left`, started by the After
  of the write; each is named as a variant of the card that uses it and kept in a `reads/` folder, since no card
  names them (`manage.drop-collection`, `manage.validation`, `field.convert-type`).
- **Q83** — `field.convert-type` as built in M21, while the runner gives no Operation its replies (Q58): the
  notification *Converted `<field>` to `<type>` in `<k>` documents of `<collection>`.* gives the count confirmed
  before the write, and the line *`<j>` values couldn't be converted and kept their type.* comes as a second
  notification, a warning, from the count read after the write, since the first is shown before that count is
  known; the second has no **Undo**, which stays on the first (`field.convert-type`, `undo.notification`).
- **Q84** — `manage.rename-collection` as built in M21: the collection's tab is not closed and opened again under
  the new name, it is changed in place to show the new name (the tabs' `shows-changed`), so that it keeps its place
  in the tab strip, its id and with them the query that was run and its section; the other tabs on the old name
  stay, as the card says. The references are not forgotten, since `relation.detect` is not built yet (M34); the saved
  queries *for me* and the recent queries are moved through the stores the main process keeps of them (`manage.rename-collection`, `tab.open`, `tab.close`, `saved-query.save`).
- **Q85** — `manage.edit-view` and `manage.edit-validation` as built in M21: Go to offers them while the active tab
  shows the Definition or the Validation section of a connection that is not read-only; whether the text differs
  from what was read is known only in the window, which leaves **Save** disabled and makes `Ctrl+S` and the command
  do nothing when it does not. **Read-only** is said by the status line, as for every page; the section's toolbar
  does not repeat it (`manage.edit-view`, `manage.edit-validation`, `manage.definition`, `manage.validation`).
- **Q86** — Go to keeps one row a title, and M14's `value.rename-field` and M21's `field.rename` were both **Rename
  field…**: Go to lists the first as **Rename hash field…**, as Q75 did for **Copy Redis value**; the row menu of the
  hash keeps **Rename field…** (`value.rename-field`, `field.rename`).
- **Q87** — GridFS as built in M33, the transfers: Datardo chose the least surprising behavior where the cards are
  silent, and the author may decide otherwise. An upload starts with an app step that checks the files on the disk,
  which stops it before anything is deleted or written when a file chosen is gone or has another size; the chunks of a
  file are written by an app step of their own, which refuses itself on a read-only connection (the runner's guard asks
  only of engine steps) and does not stop the insert of the chunk being sent, so that **Cancel** is read before the next
  chunk and no insert lands after the chunks are deleted; an insert of a chunk, and that deletion, may take 30 s. A
  download is read through the driver's `GridFSBucket` with the engine's methods `openDownload`, `readDownload` and
  `closeDownload`, a download kept like a cursor; the folder of a copy of `gridfs.open` is made when it is missing, and
  the copies a quit could not delete are deleted at the next start. A file or an app step that takes long says how far
  it is (`progress` of the runner's ports, the `detail` of a work in progress, at most every 200 ms) and stays
  cancellable when it is a plan's only step; when it is cancelled it may say its own text in place of how far the plan
  went (`Cancelled` carries `said`: *Download cancelled.*, *Uploaded 1 file (717 KB) to Local › shop › fs, cancelled.*).
  An upload of several files whose one group fails on the server goes on with the others, and its notification is the
  one known before it ran, with the runner's warning naming the steps that failed. (`gridfs.upload`, `gridfs.download`,
  `gridfs.open`, `runner.progress`, `runner.cancel`, `runner.notify`).
- **Q88** — GridFS as built in M33, the page: a text field of a question may carry the part of its default that is
  selected when it opens (`selection`), which `gridfs.rename` uses for the name up to its extension; the save dialog of
  a download opens in the home folder; the page reads only while its connection is connected, and every refresh of
  the connection (any write made through Datardo) reads it again and forgets the previews; `↑` and `↓` select the row
  above and below, `Shift+F10` opens the menu of the selected row, and the `…` buttons are reached with the mouse only;
  the status line keeps its own **Read-only** with its own tooltip (`nav.status-line`). In Go to, **Upload files to
  GridFS bucket…** is `gridfs.upload` (two commands never share a title), and the commands of the area are offered
  when the active tab is the page of a bucket (`gridfs.create-bucket` when it is of another place of a database): those
  of a file act on the selected row and do nothing with none, and **Open GridFS bucket** shows the bucket's tab again.
  (`gridfs.show`, `gridfs.rename`, `gridfs.download`, `palette.run-command`, `nav.status-line`).
- **Q89** — The values of lists, sets, sorted sets and streams as built in M15, where the cards say otherwise or say
  nothing; each is the least surprising behavior found, until the author decides: Go to lists **Add scored member…**
  and **Remove scored members…**, since **Add member…** and **Remove members…** are the set's and Go to keeps one row
  a title; the forms of **Push…**, **Add member** of a set and of a sorted set have **Element as** or **Member as**
  (**Text**, **JSON**, **Hex**) beside their field, as **Add field** has (Q75); the form of **Trim…** of a list has no
  live *Keeps N of M* line under it, since a form of the runner cannot compute one, and its confirmation says what is
  removed; an ID typed in **Add entry** is compared, before `XADD`, with the `last-generated-id` of `XINFO STREAM` and
  refused as `/invalid` with *The ID must be greater than the last one, 1700000000000-4.*, and with `*` or `ms-*` the
  notification says *Added an entry to events.*, not the ID the server gave, which a plan does not see (Q58); for the
  same reason the notifications of **Remove…** of members, **Delete entries** and **Trim…** of a stream give the counts
  known before the write, and their texts from the reply exist and are tested but are not reached, as in Q72; after
  **Push…**, **Add member** and **Add entry** the table is read again from its first page with nothing selected (Q75),
  except a new entry with **Newest first**, which is selected; the marker of **Remove…** of elements is drawn by the
  window (32 hexadecimal digits from `crypto.getRandomValues`) and passed as `args.marker`; the commands of values are
  offered in every key tab and do nothing on a value of another type; a double click on the **Member** of a sorted set
  says *A member cannot be changed: remove it and add another.*, as for a set; a sorted set whose read fails is read
  again with the older commands after any failure, not only one that names `REV` or `BYSCORE`; the form of **Add
  entry** and of **Add a copy…** is drawn by the window from the question's `about`, as the insert dialog is; the rows
  of the groups, consumers and pending entries are chosen with buttons in their first cell (`aria-pressed`), and the
  tab **Entries** of the section bar carries no `data-feature`; a pending ID is shown by reading **Entries** from that
  ID to that ID, the entry selected; the problem line under a toolbar uses `--color-danger`, which M14 drew in
  `--color-danger-text`, unreadable in the light theme. (`value.push-element`, `value.trim-list`, `value.add-member`,
  `value.add-scored-member`, `value.remove-scored-members`, `value.remove-members`, `value.remove-elements`,
  `value.add-entry`, `value.delete-entries`, `value.trim-stream`, `value.read-sorted-set`, `value.change-score`,
  `value.stream-groups`, `value.show`).
- **Q90** — *Open, for the author.* The setup of the MCP server as built in M29: the brief of the milestone spoke of a
  one-step setup that writes the configuration files of the common assistants after showing what will be written,
  while the card `mcp.setup` only copies the command for Claude Code or the JSON configuration to the clipboard. M29
  follows the card: Datardo reads and writes no file of another application. Writing an assistant's file would be an
  outward-facing action, to be confirmed each time; whether to add it, for which assistants and where their files
  are, is for the author to decide, in a card of its own. (`mcp.setup`).
- **Q91** — *Open, for the author.* The tools offered as built in M29: a tool is offered only once its feature is
  built (the roadmap's rule), so seven of the 42 tools are left out of `tools/list` and answered as unknown tools
  until their milestones: `open_explain` (`explain.show`, M23), `open_watch` (`watch.show`, M27), `index_advice`
  (`advisor.show`, M30), `open_monitor` and `sharding_status` (`monitor.show`, M30), `describe_relations`
  (`relation.detect`, M34) and `open_search` (`search.show`, M34). The roadmap names the monitor, the advisor, the
  relations and the search; the explain and watch tabs are held back by the same rule. The server's instructions name
  only the tools offered. Each milestone that builds one of these features adds its tool back to
  `src/features/mcp/index.ts › waitingTools`. (`mcp.read-data`, `mcp.performance-tools`, `mcp.deployment-tools`,
  `mcp.data-model-tools`, `mcp.tab-tools`). *On 2026-11-25, after M42, the four still waiting although their cards
  were built (`open_explain`, `open_watch`, `describe_relations`, `open_search`) were offered, and `relation.detect`
  became an app action the tools may ask for: M23, M27 and M34 had not added them back.*
- **Q92** — The MCP server in the main process as built in M29, where the cards say nothing: the tools of Redis use
  the connection's own client, which names the database of each request (Q65), so that the database of the user's
  tabs never moves; every request a tool sends passes a guard of its own before it leaves (the methods and commands
  that read, `profile` only as `-1`, `CONFIG GET` only of `slowlog-log-slower-than`, a pipeline without `$out` or
  `$merge`), which answers *Datardo's MCP server only reads: <command> was not sent.*; the line *New access token: the
  old one no longer works* is written by the server under the source **MCP** rather than by the plan of
  `mcp.access-token`; the entries of the setup dialog carry their elements (`mcp.log@dialog`,
  `mcp.change-port@dialog`, `mcp.access-token@dialog`) on their radio buttons; the accessible name of the top bar's
  **MCP** button is its tooltip (*MCP server: off. Click to set it up.*), and its dot is
  `mcp.status@top-bar`. (`mcp.server`, `mcp.access-token`, `mcp.setup`, `mcp.status`).
- **Q93** — Export, import, copy and backups as built in M25, the runner: Datardo chose the least surprising
  behavior where the cards are silent, to be confirmed. The steps whose documents come from a file, a query, an import
  or generated values are engine steps with a feed (`FedStep`): the runner reads the feed through a port of the main
  process and sends each batch as the step's `insertMany` or `bulkWrite`, looks at **Cancel** between two batches and
  never in the middle of one, and counts each document refused with code 11000 as a duplicate and any other as failed;
  the steps fed from one archive run together, so that the file is read once. The message that ends a copy, an import,
  a generation or a restore is written by its feature from what the runner counted (`fedSummary`), not from replies
  given to the feature: this is apart from Q58, which stays to be decided. The writers of an export and of a backup
  send their own notification, done, cancelled or failed, as the writer of `key.export` does (Q65), and the runner then
  says nothing of its own. A plan of one file step that writes stays cancellable while it runs. An import is cut into
  steps of 1,000 documents, each fed with its documents, so that the progress reads *1,000 of 2,500*; a copy that
  replaces documents reads, before each batch, the documents it replaces for the undo history, and asks the question
  of `undo.record` when they go past its limits; a restore records one operation per collection and leaves out a
  collection of more than 10,000 documents; **Undo** is offered in the notification when one operation was recorded,
  also on a warning. The engine reads a query's documents as stored, in bytes (`cursorNextBytes`), so that an export, a
  copy and a backup keep every type and byte. (`runner.run`, `transfer.copy-collection`, `transfer.import`,
  `transfer.generate`, `transfer.export`, `backup.create`, `backup.restore`, `undo.record`).
- **Q94** — Export, import, copy and backups as built in M25, the features: the system's file dialogs are reads of
  the application, one action for each of the two areas, each starting in the folder last chosen in its area
  while Datardo runs, then in the home folder; a dialog closed ends the feature with nothing done and nothing said.
  **Open** and **Reveal** of an export, and **Copy mongorestore command** and **Reveal file** or **Reveal folder** of a
  backup, start the feature again with the path in its arguments, which gives one step of the application. A backup to
  a folder is one file step, written by the writer of `backup.create`, where the card lists a step per file: the
  folder is made first, never one that exists, and **Cancel** or a failure deletes it whole. An export to CSV started
  with no columns (from the tree) reads the query twice, once for the columns of every document and once to write.
  From the table, an export carries the query as last run, or the pipeline up to the stage shown, the page and the
  count shown, and the columns as drawn; **Export 2 documents…** and the entry of a row carry the `_id`s of the
  rows. A copy, a generation and a backup refuse a connection that is not connected with *Could not connect to
  \<name\>: not connected*, its reason when the connection gave one, rather than connecting first. In a restore,
  *Not restored* stays a sentence of its own, after the counts. (`transfer.export`, `transfer.import`,
  `transfer.copy-collection`, `transfer.generate`, `backup.create`, `backup.restore`, `backup.folder-layout`).
- **Q95** — The document history as built in M27, while the runner gives no Operation its replies (Q58): after
  **Restore** the page says *Restored `<_id>` as of `<time>`.* (or *Inserted `<_id>` again…*) from the plan that ran,
  and reads the oplog again; *The document was deleted meanwhile* is not reached, its `afterReplies` waiting for Q58.
  Apart from Q58: the read of the oplog, window after window, runs in the main process as one app action,
  which answers with the oplog's ends, the writes, where it stopped, the document as it is now and
  Datardo's own writes; `history.read-writes` started with a window is still the query of that window. The page reads
  again when `history.show` makes its tab active again for the same document, and when the tree is refreshed for the
  connection. The document of a version in the inspector is shown as text (mongosh syntax), not as a tree.
  (`history.show`, `history.read-writes`, `history.version-detail`, `document.restore-version`).
- **Q96** — Watch changes as built in M27: the stream is kept by the main process, the window draws the page from
  the app's state; a closed tab, **Stop** and quitting close the server's cursor,
  waiting up to 1 s for the `getMore` in flight (its `maxAwaitTimeMS`) rather than leaving the cursor open on the
  server. The page draws at most one batch of change events every 150 ms. What the toolbar remembers (the types
  hidden, the search, and the text of **Filter** and **Current document on update** while the stream is stopped) is
  an Operation with an app step, `watch.visible-events:remember`, as D57 says of what Datardo remembers, so it is in
  the log; the tab keeps it in an optional field of its memory, `watch`, which needs no new version of the saved tabs.
  An error of `watch.enable-pre-images` reaches the page as the runner's message of a failed step, which the page
  writes as *Pre-images not enabled: `<message>`*. The notification of `watch.export` has no **Show in folder**, since
  no feature shows a file in the file manager (Q39). **Watch changes** under **Pages of** in the tree starts
  `watch.show` on the connection, so that the tab is named after the connection; the same page opened from Go to,
  from a pin, from **Open** in the menu of the page in the tree or from the MCP tool is a page tab titled *Watch
  changes*, as `connectionPageShows` makes it, and is not the same tab. (`watch.show`, `watch.stream`, `watch.stop`,
  `watch.visible-events`, `watch.enable-pre-images`, `watch.export`, `tree.pages`).
- **Q97** — The Pub/Sub page as built in M18: the rows selected, the row inspected, the name typed, the format of the
  inspector and the list **Active channels** live in the window; the kind of the field and the filter are kept with
  the tab 600 ms after the last change, as the Server page keeps its choices, by `pubsub.show` with `{ choices }`,
  whose app step writes one line in the Log (*keep the kind and the filter of the Pub/Sub page of
  Cache local with its tab*); **Copy**, **Export…** and their commands in Go to are started with the rows the window
  has selected and the filter it shows. The page is built as Q34 says (one row per event, 10,000 rows, an empty
  prefix follows every message), which stays open for the author. (`pubsub.show`, `pubsub.filter`, `pubsub.copy`,
  `pubsub.export`, `pubsub.inspect`).
- **Q98** — The file of `pubsub.export` as built in M18: the system's save dialog is a Read of its own,
  `pubsub.export:file`, which the main process answers with the path or `null`, opened in the Documents folder with
  the name the card gives; a dialog closed writes no file and notifies nothing. The notification has no **Show in
  folder**: no feature reveals an exported file (`key.export` has none either), and one would be a card of its own.
  (`pubsub.export`, `runner.notify`).
- **Q99** — The Pub/Sub connection as built in M18: `pubsub.follow-oplog`'s step *open the Pub/Sub page of Cache
  local* opens or activates the tab itself, as `tab.open` does, since a plan started from a step waits in the
  runner's line behind the plan of that step when neither has an engine step; a page that comes back after its
  connection closed shows **● Listening** only once the row of the gap is in its list. (`pubsub.follow-oplog`,
  `pubsub.reconnect`, `runner.run`).
- **Q100** — The list **Active channels** as built in M18: a refused `PUBSUB CHANNELS` shows the server's own words in
  the sentences of the card and, as every Read that fails, a notification; the list is then read again only with
  **Refresh** or a change of its filter, not every 5 seconds, so that the notification does not come back by itself.
  **Subscribe** on a channel sends its name as `console.reply` writes a string when it needs quotes. (`pubsub.channels`,
  `runner.notify`).
- **Q101** — Users and roles as built in M32, what the window adds that no card says: the names of the regions and
  of the controls without a text of their own (*Sections of Users and roles*, the toolbar *Users and roles*, *Actions
  of*, *Select a user or a role to see it here.*, *Role*, *Database of the role*, *Database of the role to grant*);
  the controls of the page start their features on the connection, the database in their arguments, so that the Log
  writes `db.getSiblingDB("shop")` as the cards say (the runner writes `db` for the database of its target); the
  **Database** chosen is kept as the tab's section, so it comes back with the tab, while the section shown, the filter
  and **Built-in roles** are kept in the window only (`user.show`, `user.inspect`).
- **Q102** — A name the server already has (`user.create`): the window follows the outcome of **Create user** and,
  when its step failed, starts the feature again with the dialog's answers as they were (`args.retry`) and the
  server's error (`args.failure`), which the dialog shows above its fields; the failed step's error notification is
  shown too. The password is not sent back through the main process: the window keeps the one it sent, for that
  dialog only, until it is answered or closed (T21, D41). A **Create user** started by a notification or by anything
  but the page and Go to is not followed (`user.create`).
- **Q103** — The dialogs of the user area check what the plans refuse (no name, no password, custom data, privileges
  that cannot be read or are not a list) with the same functions before they answer, so that they stay open with what
  was typed; the plans still refuse with their codes when they are answered otherwise. **Grant** empties its field
  once the role is granted. From Go to, **Grant role** grants what the field holds, or puts the focus in it when it is
  empty, and **Revoke role…** puts the focus on the first `✕` of the selected user, since no card names the role it
  revokes; the other commands act on the selection of the active page (`user.grant-role`, `user.revoke-role`).
- **Q104** — A read of the Users and roles page that the server refuses shows its message in place of the table, as
  the card says, and the runner also notifies it as an error, as it does for every failed read; the second may be
  noise on a server where the user lacks `usersInfo` or `listDatabases` (`user.show`, `runner.notify`).
- **Q105** — The index dialog and the search index dialog as built in M22, while the runner gives no Operation its
  replies (Q58): the window draws them from the question's `about` (`index.dialog@dialog`,
  `index.search-dialog@dialog`), keeps the dialog answered drawn and locked while its plan runs, and decides when the
  plan has ended whether it closes or opens again with what was typed (`dialogOutcome`, a pure function of the
  area). The server's errors are read from the lines the runner wrote in the Log for the feature while the plan ran
  (`[index.edit] failed: …`), in the order of its steps; a dialog is followed this way when it was opened from the
  Indexes section, the inspector or Go to, and a dialog opened by another start closes once answered. When the new
  definition of `index.edit` is refused and the old index is created again, the runner still shows the plan's
  notification of success (*Recreated index email_1.*) beside its warning *…: this step failed: …*; the dialog opens
  again with the server's error and *The index email_1 was created again as it was.* The exit criterion of M22 (*the
  notification says so*) is met by that warning and the dialog: a notification that says it alone needs the replies
  of Q58 (`index.dialog`, `index.search-dialog`, `index.create`, `index.edit`, `index.create-search`,
  `index.edit-search`).
- **Q106** — `index.edit` under another name, as built in M22: when the server refuses the two indexes side by side
  (codes 85 and 86) and the old index is dropped first, the last step, dropping the old index, finds nothing; it is
  marked `instead` with no step for the code 27 (IndexNotFound), so the change ends done, and the runner's warning
  lists that drop with the refused build. The runner runs the steps of an `instead` without their own `onFailure`:
  when the server refuses the two side by side and then the new definition itself, the recovery step is not run and
  the old index stays dropped; the plan fails with the server's error, shown in the dialog. To decide whether the
  runner should run nested `onFailure` (D31) (`index.edit`).
- **Q107** — The reads of the index area as built in M22: `index.list` and `index.list-search` take a failed request
  as a reply (`failedRequests: 'are-replies'`), so that `parse` tells a missing privilege or a server without search
  from an error as their cards say; the failure reaches `parse` as its message without its code, so a server without
  search is told by its message (`index.search-checks`). The Indexes section reads both lists through the bridge
  itself, as the manage sections do, when it is shown, on **Refresh**, after its own changes and while something is
  built; the fields the dialogs suggest come from `query.field-hints`, the sample the query bar's suggestions use.
  **Indexes** in the section bar and in Go to opens the section with `tab.open`, as `manage.definition` does; from
  the tree's menu, `index.show` runs a plan whose After starts `tab.open`. The commands of a row in Go to act on the
  row selected in the section (`index.list`, `index.list-search`, `index.show`, `index.dialog`).
- **Q108** — Controls of M22 with no place on their card: **Copy command** of the two dialogs and **Copy** of the
  inspector put the command on the clipboard in the window and carry no element; the table of the Indexes section
  carries `index.inspect@table`, where a click or the arrows select the index the inspector shows; the button `…` of
  a row opens its menu, as `Shift+F10` does; the search index dialog keeps **Cancel** while its plan runs, which
  closes it and leaves the plan running, since its card names no **Close**; **Dimensions** takes a whole number above
  zero and ignores anything else typed, the definition then saying what is sent (`index.dialog`,
  `index.search-dialog`, `index.inspect`, `index.show`).
- **Q109** — `relation.open-referenced`, `relation.open-referencing` and `search.open-in-collection` as built in
  M34: their plan has no After that starts `query.run`. The app step named *query.open-filtered* opens the collection tab
  with the filter, the sort and the projection in its bar, the way a saved query is loaded, and the window runs it
  as for a saved query; an After `query.run` would run the query before the bar holds the filter. The cards' **After**
  (the tab active with the query run) holds (`relation.open-referenced`, `relation.open-referencing`,
  `search.open-in-collection`, `saved-query.run`).
- **Q110** — `relation.export-svg` as built in M34: **Open** of its notification is the app action
  *relation.open-file*, which the area's own actions answer, instead of the *nav.open-file* its function named and
  no area had (`relation.export-svg`).
- **Q111** — The Search documents page as built in M34: the document of a selected item is shown in the inspector
  island as text (canonical mongosh syntax), not as the tree of `document.inspect`, and its context menu's **Open
  document** is listed as an entry point of `document.open` (`@item-menu`) (`search.show`, `document.open`).
- **Q112** — A reference cell of the table is a link only while `Ctrl` is held: the window marks the page while the
  key is down, and the cell under the pointer is underlined then; its tooltip ends on the line of `relation.follow` and, without
  `Ctrl`, a click selects the cell as before (`relation.follow`, `table.navigate`).
- **Q113** — The MCP tool `describe_relations` reaches `relation.detect` through the app action of that name, which
  samples the database again with the size the tool gives, keeps what it found for the tabs as a diagram's sample
  does, and answers with the collections and the relations; an assistant asking about a database therefore also
  refreshes the references its tabs use (`mcp.data-model-tools`, `relation.read`).
- **Q114** — The comparison of two collections as built in M35, where the cards say nothing: Datardo chose the least
  surprising behavior, to be confirmed. `compare.read` started by the page is one app action of the main process,
  which reads each side to its end in batches of 1,000 documents as stored (in bytes, `cursorNextBytes`) and gives
  them to the pairing on a worker thread (`src/runner/workers/`), so that only the `_id`s and the hashes stay in
  memory (QA11); its progress is the detail of its one item of work in progress, which a read of the application now
  may report. A filter that is not valid is refused before anything is read, with the runner's message of a refusal.
  While the runner gives no Operation its replies (Q58), *Wrote 5 documents, deleted 4 in Production ›
  shop.orders.* is written from the plan that ran, not from the server's counts; `afterReplies` waits for Q58. What
  the tab keeps (the two sides, the filter, **Ignore** and the two options) and its title are an Operation with an
  app step, `compare.show` started by the page with `{ keep }`, as D57 says of what Datardo remembers, so it is in the
  log; the tab's memory keeps them as text in `choices`. **Compare with…** from the tree reads the collections of the
  left database once, to know whether the left side is a view. **Cancel** pressed before the item of work appears
  stops it as soon as it appears. After a write the page compares again. The columns of the list are headed **Kind**,
  **_id** and **What differs**. (`compare.show`, `compare.read`, `compare.copy-document`, `compare.make-like`).
- **Q115** — The structure comparison of two databases as built in M35, where the cards say nothing: the read of both
  sides is one app action of the main process (`src/main/structure-reads.ts`), which runs each side's loop of `request`,
  `nextRequests` and `parse` at the same time and says how far each is in its item of work in progress; the page
  has no **Cancel** of its own, only the status line's. What the tab keeps (the two sides after **⇄**, **Only
  differences** or **All**, the chip, the folded groups and **Include drops in the script**) and its title are an
  Operation with an app step, `structure.show` started with `{ keep }` (D57); the folded groups are kept as a JSON
  list in `choices`. **Open in playground** titles the new playground as **New playground** does (*Playground 2*) and
  puts the caret at its first line. `structure.apply` says nothing of its own after it ran while Q58 waits: the
  runner's warning names the steps that failed, and the page compares again. (`structure.show`, `structure.read`,
  `structure.open-in-playground`, `structure.apply`).
- **Q116** — *Open, for the author.* **Schedule…** in the menu of a connection as built in M26: the card of
  `task.edit` names the menu of the connection island (`@connection-island`) and the context menu of a database, a
  collection or a view (`@tree-menu`), not the menu of a connection in the tree; the menu of `connection.menu`, the
  same everywhere, shows **Schedule…** after **Restore from backup…** on the connection island only, and its card says
  so. Should the connection's menu in the tree offer it too, under a new place of the card? (`task.edit`,
  `connection.menu`).
- **Q117** — Scheduled tasks as built in M26, the runs: Datardo chose the least surprising behavior where the cards
  are silent, to be confirmed. Every run, **Run now** included, is started by the main process (the start of
  `task.run` from the window is taken over through the bridge), connects the task's connection first when it is not
  connected, and logs a run that cannot connect as *skipped* with the reason (`task.run/not-connected`) rather than
  asking. The facts of the disk that `task.run` and `task.missed` need (the folder exists, the names taken) are given
  in the intent's arguments (`disk`), which is the main process answering as Q39 says, with no Read card. A backup of
  no database reads the databases first and leaves out `admin`, `local` and `config`; a backup reads its collections
  and leaves out the time series, which the run's note names. A plan started by a task notifies nothing of its own,
  refused or failed: the runner only logs it, and `task.notify` says it once (`runner.notify`, `runner.run`). The
  runner's queue: a plan with file steps and no engine step waits behind the other plans of the same files rather
  than behind every plan of the application, so that a scheduled export never waits for an unrelated dialog; this
  also concerns the exports and backups of M25. A CSV export of a task writes every top-level field, as an export
  from the tree does (Q94), since a task has no table to take its columns from. **Reveal** in the notification of a run and
  the output link in a task's details start `task.show` with the output's path, which shows it in the file manager
  through the application's action that **Reveal** of an export uses (Q94), where Q39 noted that no feature did
  (`task.show@list`). Retention deletes the outputs past **Keep** without a
  confirmation, as the card says; Q37 stays open. (`task.run`, `task.missed`, `task.retention`, `task.notify`,
  `task.show`).
- **Q118** — Scheduled tasks as built in M26, the page and the form: **Browse…** of the form is the element
  `task.edit@form`, though it starts the read of a folder (`task.edit:folder`) and not the plan; the databases and
  collections suggested in the form are read only while the connection is connected, and are typed otherwise. Which
  tasks have their details open is kept in the window, not in the app's state, so that two clicks never wait on the
  main process. A save the tasks file refuses (one written by a newer Datardo) leaves the form open with *Could not
  save the task: the tasks were written by a newer version of Datardo* (`task.edit/save-failed`). The link of the tray in the notes of the page opens the Settings page at its group
  **Scheduled tasks** (the place of **Keep running in the tray**, which Q39 found on no card). The statuses and
  links of a selected task are drawn in the text's color, since the colors of success and of links do not keep 4.5:1
  on the selected background. (`task.show`, `task.edit`, `task.tray`).
- **Q119** — Scheduled tasks as built in M26, the tests and the data: the exit criterion of a task *set for every
  minute* names a schedule the cards do not offer (every 1 to 12 hours, daily, weekly); it is tested with an hourly
  task whose scheduler is driven by a test clock, three runs that keep the last two outputs and leave a file of the
  user alone, against the test replica set, with the main process's part and no window. The tray and the closed
  window are covered by `task.tray`'s unit tests (Datardo keeps running when a task is enabled) and the manual
  checklist, not by a UI test. The scheduler runs in every UI test, checking first 3 s after the start, then every
  15 s. The field names of `tasks/tasks.json` and `tasks/<id>.json` are now in [data.md](data.md#the-data-folder);
  the rest of Q39 stays. (`task.run`, `task.due`, `task.tray`).
- **Q120** — The Schema section as built in M23 keeps the size chosen in **Sample** and the fields expanded in the
  window while Datardo runs, for each tab, not in the tab's memory: they are not restored with the tab, as the card
  says they are kept with it. The last sample of each tab, whether it runs, its result and how it ended, is in the
  app's state (the part `schema`), because the sample that `schema.filter-from-value` starts as its After is read in
  the main process and its result never reaches the window otherwise; the analysis runs on a worker thread of the
  bundle `workers.js` (`schema.show`, `schema.sample`).
- **Q121** — `schema.filter-from-value` puts its filter in the tab's **Filter** with the app action
  query.set-filter, which the schema area registers: the field takes the text and flashes once, and the Documents
  section does not run the query again until the user does. M24's `chart.filter-from-mark` names an action of the
  same name: one area must keep it, or the app does not start (`schema.filter-from-value`).
- **Q122** — The section bar as built in M23: **Schema** follows **Documents**, and **More** is a menu after the
  other sections with **Explain**, pressed while Explain is shown. **Schema** and **Explain** there and in Go to start
  `schema.show` and `explain.show`, whose plans make the active tab show the section (an app step `tab.activate`),
  where **Indexes** starts `tab.open`. The Explain section explains again when its tab becomes active, which is how
  **Explain** of the pipeline editor shows a changed pipeline (`schema.show`, `explain.show`).
- **Q123** — In the Schema and Explain sections, the query bar's run button becomes **Analyze** and **Explain**, and
  `Ctrl+Enter` in the filter runs them, as it runs the query; `Enter` adds a line, as everywhere in the bar, where the
  card of `schema.sample` says `Enter`. In **Aggregate**, the Schema section shows the pipeline editor's bar, without
  **Analyze**: **Sample** or Go to analyzes again (`schema.sample`, `explain.run`).
- **Q124** — Cancelling `schema.sample` or `explain.run` stops waiting at once and shows *Cancelled*, but the
  command goes on on the server until it ends or reaches its time limit: no `killOp` is sent, though `runner.cancel`
  says a MongoDB operation is stopped on the server with it when the server allows it. Their cards say Cancel ends the
  command on the server; the integration tests check only that the cancel comes while the server runs it
  (`runner.cancel`, `schema.sample`, `explain.run`).
- **Q125** — Controls of M23 with no place on their card: **Validation rules…** of the Schema section shows the
  Validation section (`manage.validation`); **Expand all**, **Collapse all**, the arrow of a field and the arrows of
  the raw output change only the window; **Create…** of a suggested index opens `index.create` on the suggested
  keys, which that dialog now opens as plain numbers (`{ status: 1 }`, named `status_1`) whatever way they are given
  (`schema.show`, `explain.show`, `explain.raw`, `index.create`).
- **Q126** — The Chart and Code sections as built in M24 keep their choices in the tab's memory, in
  `TabMemory.choices` of `session.json`, which already holds *the choices of a page's controls*, so no migration:
  `chartType`, `chartFirst`, `chartSecond`, `chartValue`, `chartSeries`, `chartUnit` and `chartLimit`, written by the
  main process each time `chart.draw` reads a chart of the tab; `codeLanguage` and `codeProgram` (`on`, `off`),
  written when `codegen.show` is started with `{ choices }`, which the section does when the language or **Full
  program** changes. **Data**, the last chart and the code shown last only as long as the window. Should the chart's
  choices be kept as soon as they change, before a chart is drawn? (`chart.show`, `codegen.show`, `tab.restore`).
- **Q127** — `chart.save-picture` asks for the file with the system's save dialog, opened in the Pictures folder on
  the proposed name, through an app read of the action chart.choose-file, as `relation.export-svg` does, where the card has a
  question; the window draws the PNG from its canvas and passes it as base64 to the file step, whose writer in the
  main process writes it beside the file and renames it over it. **Copied to the clipboard** of `codegen.copy` is the
  line of the status line for two seconds, as for the copies of the table; the plan has no After
  (`chart.save-picture`, `codegen.copy`).
- **Q128** — `chart.filter-from-mark` reuses the app action query.set-filter of the schema area (Q121) and has no
  After: the window waits for the filter to reach its state, shows the Documents section, and runs the query there,
  switching the tab to **Find** when it was in **Aggregate**, where the card says the After runs `query.run`. Its
  arguments add the tab, and take the filter as typed in the bar, read in the feature (`chart.filter-from-mark`).
- **Q129** — `chart.draw` takes the filter of the bar as typed and the pipeline of the editor, and reads them in the
  feature with the time of the context, as `explain.run` does; a `source` already read is still taken. The time on
  the line of the chart is measured by the window, from the start to the reply. Go to offers **Save chart as
  picture…** and **Copy code** only when the window has a chart drawn or code shown, which the commands' **Offered
  when** cannot know: the window leaves them out of Go to. **Chart** follows **Schema** in the section bar; **Code** is
  under **More**, after **Explain**, and **More** reads as pressed while either is shown. Cancelling `chart.draw` is
  as Q124: the aggregation goes on on the server until its time limit (`chart.draw`, `chart.show`,
  `codegen.show`, `palette.run-command`).
- **Q130** — *Settled in M31, where the three other sections are built*: the section bar shows the five sections,
  Go to offers the six commands, and the tool `sharding_status` is offered. As it was in M30: the Monitor page as
  built in M30 shows only the sections that are built, **Operations** and **Slow
  queries**: its section bar leaves out **Stats**, **Replication** and **Sharding**, Go to offers **Monitor**,
  **Monitor: Operations** and **Monitor: Slow queries** only, and a section asked for that is not built
  (`open_monitor` with `replication`, a tab restored on one) shows **Operations**. The tool `sharding_status` waits for
  `monitor.read-sharding` (M31). `monitor.read-database-stats` is registered for the **Database** lists, its step
  `list` only, before its card is built in M31 (`monitor.show`, `mcp.tab-tools`).
- **Q131** — The reads of the Monitor page take a failed request as a reply (`failedRequests: 'are-replies'`), and
  the runner now gives `parse` the server's error code with its message, `{ kind: 'error', message, code }`, so that
  the code 13 is told from 8000, 115 and 59 as `monitor.show` says. Every Read that takes failed requests as replies
  now receives the code too, where Q107 says that it receives the message alone (`monitor.show`, `runner.run`).
- **Q132** — The Log writes each step with `runner.step-text`, which writes a command of the `admin` database as
  `db.getSiblingDB("admin").runCommand({ killOp: 1, op: 4721 })`, where the card of `monitor.kill-operation` gives
  the line as `db.adminCommand({ killOp: 1, op: 4721 })`, the text the plan gives its step and the confirmation
  shows. The integration test checks the line the runner writes (`monitor.kill-operation`, `runner.step-text`).
- **Q133** — Controls of M30 with no place on their card: the Monitor page's **Refresh** and **Auto**, the filters
  and the choices of its sections, **Copy**, **Copy query** and **Show operations** of the inspector island change
  only the window or start the page's own reads and carry no element; the advisor's **Refresh**, **Copy**, **Open**,
  **Explain**, **+N more queries**, **Hide**, **Unhide** and **Drop…** carry none either, as `advisor.show` lists no
  place for them. The values typed in the profiler's and the threshold's controls are kept in the window until
  **Apply** runs, not with the tab (`monitor.show`, `monitor.slow-queries`, `advisor.show`).
- **Q134** — The Monitor page knows which namespaces are views from what the tree island has read of their databases:
  a view whose database the tree has not listed is taken as a collection, so **Create index…** is not refused there
  with `monitor.create-suggested-index/view` and the server's error is shown instead (`monitor.slow-queries`,
  `monitor.create-suggested-index`).
- **Q135** — `index_advice` reads through the runner of the main process the reads `advisor.show` sends (the app
  action `advisor.analyze`), for a database or one collection. The stand-ins of `mcp/tool/explain.ts` (`explain_query`)
  and `mcp/tool/slow-ops.ts` (`slow_queries`) are not replaced by the features of M23 and M30: they read the same
  fields, and replacing them changes what those tools write (`mcp.performance-tools`, `advisor.analyze`).
- **Q136** — The replies recorded for the Stats, Replication and Sharding sections are of MongoDB 8.2 only
  (`test/fixtures/replies/mongodb-8.2-monitor-*.json`): no server of 4.2, 6.0 or 8.0 was at hand, where the exit
  criteria of M31 ask for all three. The replies of a mongos and of a shard are built by hand in
  `test/unit/monitor/sharding-replies.ts` after the shapes MongoDB documents; the integration tests also run the
  Sharding reads, the balancer and the balancing of a collection against a cluster of their own (a config server, two
  shards and a mongos of 8.2, started from the binaries next to `MONGOMS_SYSTEM_BINARY`, skipped without a mongos).
  To be recorded again from older servers when they are available (`monitor.read-server-status`,
  `monitor.read-database-stats`, `monitor.read-collection-stats`, `monitor.read-replication`, `monitor.read-oplog`,
  `monitor.read-sharding`, `monitor.read-sharding-events`).
- **Q137** — `monitor.set-collection-balancing` as built in M31 always says the way of `configureCollectionBalancing`
  in its notification and in the section, also when a server older than 5.3 ran the step `config.collections`
  (`noBalance`) instead, and it never refuses with `monitor.set-collection-balancing/not-sharded` after the update
  matched nothing: both follow the replies of its steps, which the runner does not give an Operation until Q58 is
  decided. Its `afterReplies` is written and tested but not called (`monitor.set-collection-balancing`, `runner.run`).
- **Q138** — *Its steps answered on 2026-11-28 by [D84](#d84--a-read-can-go-on-in-the-core-call-after-call)*: the
  core carries the steps of the statistics, of the replica set and of the cluster, and keeps the last full read's
  cluster for the automatic refresh to merge with. Before: the reads of the Stats, Replication and Sharding sections
  that take several steps are sent by the window one after the other, each step a Read of its own through the bridge: the databases listed, then their `dbStats` 8
  at a time, a batch after the other (so never more than 8 at once); the collections of a database the same way;
  `hello`, then on a replica set the 5 requests of the set; the cluster through a mongos step by step
  (`parts/sharding-reading.ts`). The tool `sharding_status` sends the same steps through the runner of the main
  process (the app action `monitor.sharding`, as Q135 does for `index_advice`). The **After** of
  `monitor.step-down`, `monitor.set-balancer` and `monitor.set-collection-balancing` starts a Read whose result the
  section does not receive: the section reads itself again 1.5 s (Replication) or 1 s (Sharding) after the Operation
  is done, and shows the Operation's sentence in a status line above its tables as well as in the notification
  (`monitor.stats`, `monitor.replication`, `monitor.sharding`).
- **Q139** — What M31 shows that the cards do not name: a database or a collection selected in the Stats section is
  shown whole in the inspector island, with **Copy**; a member of the replica set as its entries of
  `replSetGetStatus` and `replSetGetConfig`; the shards and the Distribution bar take the colors `--color-chart-1` to
  `--color-chart-12` in the order of the shards. A section of several tables keeps its height and the panel scrolls,
  each table showing up to 10 rows; a table of the Server page and of the Monitor page with up to 10 rows now takes
  the height of its rows and of its horizontal scroll bar, which hid the last row under the header. The filters and
  the choices of the sections change only the window or start the section's own reads and carry no element, as Q133
  says for M30 (`monitor.stats`, `monitor.replication`, `monitor.sharding`, `server.show`).
- **Q140** — M36 keeps the place of the selection bar of a collection tab while no row is selected: an empty band
  between the query bar and the table, so that selecting a second row does not push the table down (R10.8). The band
  could instead be part of the pager row, which is always shown, and the table would gain its height. Should the
  selection bar move to the pager row? Until the author answers, it stays where its card puts it
  (`table.selection-bar`). M47's polish of the query bar asks for no empty band above the table, so M47 takes the
  pager row: the bar is at the left of the paging row while more than one row is selected; the author confirms or
  takes it back.
- **Q141** — On a Linux desktop that Chromium does not know, such as Hyprland, Electron picks the `basic_text`
  backend of `safeStorage` even when a secret service such as gnome-keyring answers on D-Bus: Datardo then says
  it has no keychain and saves no password (D26), although the system has one. Datardo could start Electron with
  `--password-store=gnome-libsecret` on Linux when `XDG_CURRENT_DESKTOP` is not one Chromium knows and a secret
  service answers. Should it? Until the author answers, Datardo leaves Chromium's choice as it is
  (`connection.secrets`).
- **Q142** — With the query put at the right (`query.position`), a window 1,280 pixels wide with the explorer and the
  inspector island shown leaves the main island 568 pixels, and the query stays above the table until the explorer is
  hidden. `nav.layout` could narrow the inspector island, down to 240 pixels, before the query falls back above.
  Should it? Until the author answers, the pane takes its room from the table only
  ([D71](#d71--the-query-beside-the-results-is-a-setting-and-its-pane-takes-its-room-from-the-table)).
- **Q143** — The Formatting view of the inspector island has the key `Ctrl+Shift+F` (`nav.toggle-inspector`), which
  many programs give to searching everywhere. Is it the right key? Until the author answers, it is the one the cards
  give.
- **Q144** — The dialog **Choose a color** returns a color like a question of `runner.ask`, which has four forms
  (text, pick one, pick many, a form). Should `runner.ask` gain a fifth form, a color, drawn by
  `connection.custom-color`, or should the dialog stay a View of its own that answers like a question? Until the
  author answers, it is a View of its own.
- **Q145** — M37 lets the main process open only files this session wrote (R14.10). **Reveal** of a scheduled task's
  output (`transfer.export`, `task.show`) shows files of earlier sessions, and `gridfs.open` checks the type of its
  copies only. Should both also refuse a path the main process did not make? Proposed: yes for the copies of
  `gridfs.open`, which are all in its private folder.
- **Q146** — With the Views in Rust ([D76](#d76--every-feature-is-a-rust-function-the-window-draws)), the core computes
  the view of each open page when the app's state changes and sends it to the window, which keeps only its own state
  (what is hovered, scrolled or being typed). The Views could instead stay in TypeScript and be computed in the window
  from the state the core sends: less traffic on the bridge, but a part of the product in TypeScript. Should they?
  Proposed: no. *Answered on 2026-11-25 by [D76](#d76--every-feature-is-a-rust-function-the-window-draws)*: the
  author's choice kept the Views, the texts and the types in the window, which calls them while it draws.
- **Q147** — *Answered on 2026-11-26 by [D82](#d82--the-windows-tests-drive-the-real-core-through-a-test-bridge-with-playwright)*:
  Playwright drives the page in its WebKit and Chromium, and the real core through a test bridge.
- **Q148** — At the switch ([D77](#d77--the-rust-application-is-built-beside-the-electron-one-then-replaces-it)), the
  passwords kept by the Electron application are in a file encrypted by `safeStorage`, whose key is protected by DPAPI
  on Windows, by the Keychain on macOS and by the secret service on Linux. The Rust application can read that file once
  and write it again with its own key, or ask for every password again. Proposed: read it once, and ask only for those
  it cannot read.
- **Q149** — *Answered on 2026-11-26 by [D81](#d81--the-licenses-the-crates-of-tauri-and-of-the-drivers-bring)*:
  Unicode-3.0 and Zlib for every crate, the others only for the crates named.
- **Q150** — The runtime of the playground today is TypeScript run by Node: the rewrite of the script (with `acorn`),
  its BSON values (with `bson`), its cursors and what it prints. In QuickJS
  ([D78](#d78--the-playground-runs-in-quickjs-in-a-process-of-its-own)) it can stay JavaScript, bundled into the binary and loaded
  into each run, without `node:vm`, which a fresh context of QuickJS replaces; or it can be written in Rust and given to
  QuickJS as classes. Proposed: it stays JavaScript, so scripts behave as they do today, and only the messages to the
  core are written again.
- **Q151** — Under Tauri the window has no system frame on Windows and Linux, and Datardo draws Minimize, Maximize and
  Close itself (`window.frame`); on Windows 11 the snap layouts that the system's Maximize button opens are lost. Keep
  Datardo's buttons on Windows, or give Windows its system frame back? Built with Datardo's buttons until the author
  answers.
- **Q152** — `tauri-plugin-notification` asks from the page whether notifications are allowed, and the page has no
  permission for it ([D79](#d79--the-crates-of-the-core): the page gets none of the plugins'), so the window's console
  shows one refused call at start; nothing breaks. Grant the page only `notification:allow-is-permission-granted`, or
  leave the refusal? Left as it is until the author answers.
- **Q153** — *Answered on 2026-11-28 by [D83](#d83--the-check-for-a-newer-version-uses-reqwest)*: `reqwest`
  0.13 on the engines' `rustls`.
- **Q154** — *Answered on 2026-11-28 by [D84](#d84--a-read-can-go-on-in-the-core-call-after-call)*: a continuing
  read, `key.scan` first.
