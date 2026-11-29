# Home

The page Datardo opens with, for every engine: what it shows on the first run and afterwards, **Jump back in**, every
saved connection as a card in its folder, the filter by text and by engine, **Connect** and **Go to**, and the menu
of a card. Home shows and starts; the features that add, edit, organize and remove connections belong to the
connection area, and this page names them.

Home is a tab of the app (`tab.open`): it belongs to no connection, and opening it leaves the current connection as
it is.

### `home.show` — The Home page

Where a run of Datardo starts: the way back to what was used last, and every connection one click away.

- **Kind**: View
- **Engine**: Any
- **Function**: `src/features/home/show.ts › view(state)`
- **Entry points**: **Home** on the rail (`@rail`); `Alt+Home`; Go to (**Home**); on macOS **Go › Home**
  (`@app-menu`). It is the tab Datardo starts with when no tab is restored (`tab.restore`), and the tab that opens
  when the last tab is closed (`tab.close`).
- **Reads**: the saved connections with their folders and their states; the recent places (`palette.recent`).
  Nothing is asked of a deployment: Home connects nothing by being shown.
- **Shows**:
  - **No saved connection** (the first run, or after the last one was removed), in the middle of the page
    (`@empty-state`): Datardo's icon, **Welcome to Datardo**, the line *A client for MongoDB and Redis. Add a
    connection to begin.*, and the buttons **Add connection** (`connection.add`) and **Import connections…** (the
    import of connections from a file, of the connection area).
  - **With connections**, from the top:
    1. a row with the filter field, which reads *Filter connections*; the engines **All**, **MongoDB** and **Redis**
       (`home.filter`); at the right **Add connection** (`connection.add`) and a `…` button with **Import
       connections…** and **Export connections…** (the import and the export of connections, of the connection
       area);
    2. **Jump back in** (`home.jump-back-in`), when there is a recent place;
    3. **Connections**: the cards, by folder (`home.connections`).
- **States**:
  - The page follows what happens while it is shown: a connection that connects, fails, is added, renamed or removed
    changes its card at once.
  - The filter leaves no card: *No connection matches "\<text\>".* and **Clear filter**; **Jump back in** stays.
  - The page scrolls as a whole; the row of the filter stays in sight at the top.
  - It has no sections, nothing to inspect (the inspector island is not shown: `nav.inspector`), and its path in the
    scope bar is `Home`.
  - With the focus in the page, typing a character puts the focus in the filter field and types there.
- **Commands**: `home.show`.
- **Uses**: `connection.add`, `home.filter`, `home.jump-back-in`, `home.connections`, `home.card`, `palette.recent`,
  `tab.open`, `nav.empty`.
- **Ported from**: *New in Datardo*. It takes the place of Mongoster's tree of every connection and of its welcome
  text: `package.json` (`viewsWelcome`), `src/tree.ts`.

Acceptance:

- [ ] The first start shows **Welcome to Datardo**, *A client for MongoDB and Redis. Add a connection to begin.*,
  **Add connection** and **Import connections…**, and no filter.
- [ ] **Add connection** starts the feature that adds a connection; when it is saved, Home shows its card and the
  welcome is gone.
- [ ] With saved connections, Home shows the filter row, **Jump back in** (when something was opened before) and
  **Connections**.
- [ ] Showing Home with ten saved connections, none connected, opens no connection to any server.
- [ ] A connection that fails while Home is shown shows *Failed* on its card without a refresh.
- [ ] `Alt+Home` from a collection tab makes the Home tab active and leaves the same connection in the explorer.
- [ ] Removing the last connection brings the welcome back.

### `home.jump-back-in` — Jump back in

The things used last, to go on from where the work stopped.

- **Kind**: View
- **Engine**: Any
- **Function**: `src/features/home/jump-back-in.ts › view(state)`
- **Entry points**: the first part of Home under the filter row (`@home`).
- **Offered when**: there is at least one recent place (`palette.recent`).
- **Shows**: one row that wraps ([D90](../decisions.md#d90--the-sketches-chosen-for-m45-and-m46)): the heading **Jump
  back in**, then the first 8 recent places *(Datardo's choice)*, most recent first, then **Clear** at its end. Each
  place is a chip: the dot of its connection in its color, the icon of its kind (a collection, a view, keys, a key, a
  document, a page) and its title (`tab.title`); its whole path, connection first (`Local / shop / orders`), is its
  tooltip and what a screen reader says after its title.
- **States**:
  - A click, or `Enter` with the focus on it, opens it (`tab.open`) on the section it had, and connects its
    connection if needed. A click with the middle button or with `Ctrl` opens it in the background.
  - What is open in a tab already is listed like the rest; a click makes that tab active.
  - A playground file that is not open is opened by `playground.open-file` with its path, with no dialog.
  - Its context menu has **Remove from Jump back in** (`home.forget-recent`).
  - The filter of the cards does not change this part.
  - `Left` and `Right` move between the items.
- **Uses**: `palette.recent`, `tab.open`, `tab.title`, `home.forget-recent`, `playground.open-file`.
- **Ported from**: *New in Datardo*.
- **Differs**: (M46) The heading is above the places, with **Clear** at its right; each place is a card of two lines,
  its icon, title, dot and the name of its connection, then its path without the connection (`shop / orders`).

Acceptance:

- [ ] After the tabs of `orders` and then `users` of Local were active, **Jump back in** starts with `users`, then
  `orders`, each a chip with the dot of Local, whose tooltip is `Local / shop / users` or `Local / shop / orders`.
  *(differs)*
- [ ] **Jump back in** with 3 places is one row: the heading, the 3 chips and **Clear**. *(differs)*
- [ ] A click on `orders` after a restart opens its collection tab and connects Local.
- [ ] With 12 recent places, 8 are shown.
- [ ] On a first run, with no recent place, Home shows no **Jump back in**.
- [ ] Typing `prod` in the filter leaves **Jump back in** as it was.
- [ ] A click with the middle button on an item adds its tab and leaves Home active.

### `home.forget-recent` — Remove a recent place

Takes one thing, or everything, out of **Jump back in** and of the recent places of Go to.

- **Kind**: Operation
- **Engine**: Any
- **Function**: `core/features/src/home/forget_recent.rs › plan(context, answers)`
- **Entry points**: **Remove from Jump back in** in the context menu of an item of **Jump back in**; **Clear** beside
  the heading (`@home`).
- **Plan**: one app step: `forget shop.orders of Local as a recent place`, or, for **Clear**, `forget every recent
  place`.
- **Danger**: None.
- **Read-only**: Allowed, because it writes nothing to a deployment.
- **Undo**: Cannot be undone: nothing is written to a deployment, so nothing is recorded. Opening the thing again
  makes it a recent place again.
- **After**: the item leaves **Jump back in**, and the next recent place, if any, takes the last spot; Go to no
  longer lists it under **Recent** (`palette.recent`). After **Clear**, **Jump back in** is not shown. Open tabs,
  pins, saved queries and the places of **Back** are untouched.
- **Uses**: `palette.recent`, `home.jump-back-in`.
- **Ported from**: *New in Datardo*.

Acceptance:

- [ ] **Remove from Jump back in** on `orders` removes it from Home and from **Recent** in Go to; the tab of
  `orders`, if open, stays open.
- [ ] With 9 recent places, removing one of the 8 shown brings the ninth into view.
- [ ] **Clear** removes the whole part from Home, and Go to with nothing typed shows no **Recent**.
- [ ] Making the tab of `orders` active afterwards lists `orders` again.

### `home.connections` — The connection cards, by folder

Every saved connection, in its folder.

- **Kind**: View
- **Engine**: Any
- **Function**: `src/features/home/connections.ts › view(state)`
- **Entry points**: the part **Connections** of Home (`@home`).
- **Reads**: the saved connections; the filter (`home.filter`).
- **Shows**: the heading **Connections**, then:
  - first the connections that are in no folder, under no heading;
  - then one group for each folder, the folders sorted by name: the name of the folder, the number of its
    connections that are shown, a `…` button, and its cards.

  In a group, the cards are in the order the connections were saved, in a grid: each card is at least 280 px wide
  *(Datardo's choice)*, and a row holds as many as fit, all of the same width.
- **States**:
  - A click on the name of a folder collapses or expands its group; which folders are collapsed is remembered across
    starts. While a filter is on, every group that has a card left is shown expanded.
  - A folder none of whose connections passes the filter is not shown.
  - The `…` button and the context menu of a folder's heading open the menu of the folder
    (`connection.folder-menu`), whose entries are on that card. The connections in no folder have no heading and no
    such menu.
  - The card of the current connection is marked with a line in its color (`nav.current-connection`).
  - With the focus on a card, the arrow keys move between the cards, across the groups; `Enter` presses the card's
    button; `Shift+F10` or the menu key opens its menu (`home.card-menu`).
  - With the focus on a card, `Ctrl+X` cuts its connection (`connection.cut`), `Ctrl+C` copies it
    (`connection.copy`) and `Ctrl+V` pastes the connection on the clipboard on it (`connection.paste`); `Ctrl+V`
    with the focus on a folder's heading pastes on that folder, and elsewhere in **Connections** in the copied
    connection's own folder. In the filter field the three keys act on its text.
  - A card can be dragged onto a folder, onto another card, or out of its folder (`home.drag-card`). While a card
    is dragged, the group it would join is marked: a folder's group under the pointer, the group of the card under
    the pointer, or the connections in no folder; a collapsed folder is a target by its heading.
- **Uses**: `home.card`, `home.filter`, `home.card-menu`, `home.drag-card`, `connection.folder-menu`,
  `connection.cut`, `connection.copy`, `connection.paste`, `nav.current-connection`.
- **Ported from**: *New in Datardo*. Mongoster's tree sorts the folders by name in the same way: `src/tree.ts`
  (`getChildren`), `src/connections.ts` (`folders`). The keys and the drags come from the connections view of
  Mongoster 0.12.0 (`Ctrl+X`, `Ctrl+C`, `Ctrl+V` of tree.copy, tree.cut and connection.paste; tree.drag).
- **Differs**: (M49) `Ctrl+X`, `Ctrl+C` and `Ctrl+V` do nothing on a card or a heading, and no card can be dragged.

Acceptance:

- [ ] With Production in the folder `Live`, Staging in the folder `Dev`, and Local and Cache local in no folder,
  Home shows the cards of Local and Cache local under no heading, then the groups `Dev` and `Live`, in this order.
- [ ] With no folder at all, the cards are shown under **Connections** with no other heading.
- [ ] A click on `Live` hides its cards and shows `Live 1`; it is still collapsed after a restart.
- [ ] With `Live` collapsed, typing `prod` in the filter shows the card of Production.
- [ ] In a main island 900 px wide, a row holds three cards of the same width.
- [ ] The context menu of `Live` shows the entries of `connection.folder-menu`; the cards in no folder have no
  heading to open one on.
- [ ] `Right` on the last card of a group moves the focus to the first card of the next group.
- [ ] `Ctrl+C` on the card of Production, then `Ctrl+V` with the focus on the heading `Dev`, adds the card of
  `Production copy` to `Dev`; `Ctrl+X` on Staging, then `Ctrl+V` on the card of Local, moves Staging out of its
  folder *(differs)*.
- [ ] `Ctrl+C` with the focus in the filter field copies its selected text, and copies no connection.
- [ ] While the card of Production is dragged over the card of Staging, the group `Dev` is marked; over the cards in
  no folder, those are marked *(differs)*.

### `home.drag-card` — Drag a connection card to another folder

Moves a connection between the folders of Home by dragging its card, as **Move to folder…** does with a list to pick
from.

- **Kind**: Operation
- **Engine**: Any
- **Function**: `core/features/src/home/drag_card.rs › plan(context, answers)`
- **Entry points**: dragging a card of **Connections** (`@home`) and dropping it on a folder (its heading or its
  cards), on another card, or on the connections in no folder.
- **Offered when**: a card is dragged with the pointer; every card can be dragged, a read-only connection's too.
- **Asks**: nothing.
- **Plan**: the step of `connection.move-to-folder`: `move Production to the folder Live` when dropped on the group
  of the folder `Live` or on a card of it; `move Production out of its folder` when dropped on a card in no folder
  or on the connections in no folder. No step, and nothing is said, when the card is dropped on its own folder, on
  itself, or outside **Connections**.
- **Danger**: None.
- **Read-only**: Allowed, because it writes nothing to a deployment.
- **Undo**: Cannot be undone from the undo history; drag it back.
- **After**: the card is in its new folder, in its place among that folder's cards by the order the connections
  were saved (`home.connections`); a notification says **1 connection moved to Live** or **1 connection moved out
  of its folder**. A folder left without a connection is gone (`connection.move-to-folder`). The clipboard is not
  touched (`connection.paste`).
- **Uses**: `connection.move-to-folder`, `home.connections`, `connection.paste`, `runner.notify`.
- **Ported from**: tree.drag of Mongoster 0.12.0, for connections (`src/paste.ts › TreeClipboard.drop`,
  `moveConnections`; `src/standalone/shell/tree.ts`, the rows' drag events). Mongoster drags rows of its tree; Datardo
  drags the cards of Home, where it keeps its connections.

Acceptance:

- [ ] Production, in the folder `Work`, dragged onto the heading `Live` is in `Live`, and the notification says **1
  connection moved to Live**.
- [ ] Production dragged onto the card of Staging, in the folder `Dev`, is in `Dev`; dragged onto the card of Local,
  in no folder, it is in no folder, and the notification says **1 connection moved out of its folder**.
- [ ] A card dropped on itself, on another card of its own folder or outside **Connections** moves nothing and says
  nothing.
- [ ] Dragging the last card of `Work` out of it removes the group `Work` from Home and from the connection
  switcher.
- [ ] `Escape` while dragging puts the card back and moves nothing.
- [ ] A connected connection dragged to another folder stays connected, with its tabs open.
- [ ] A connection copied before the drag is still the one **Paste** pastes.

### `home.card` — A connection card

One saved connection: what it is, where it leads, how it is, and the button to go there.

- **Kind**: View
- **Engine**: Any
- **Function**: `src/features/home/card.ts › view(state)`
- **Entry points**: each card of **Connections** (`@home`).
- **Reads**: the connection as it is saved (never its connection string, which stays in the secret storage:
  `connection.secrets`), and its state.
- **Shows**:
  - a band in the color of the connection, at the left edge: one of the eleven presets drawn with its token, or a
    custom color as it is (`connection.color-presets`); the theme's neutral mark when it has no color, which is not
    the preset **Gray**;
  - its name, cut with `…` when it does not fit;
  - its engine, **MongoDB** or **Redis**, and, while it is connected, the version (`MongoDB 8.0`);
  - its address, without credentials (`home.address`);
  - its marks, in this order, each only when it applies: **Read-only**, **SSH** (it goes through an SSH tunnel),
    **redis-oplog** (a MongoDB connection linked to a Redis connection: `connection.link-redis`), **Excluded from
    searches** (the connection itself is: `tree.exclude-from-searches`);
  - its state, one of the five of `connection.state`, without the latency: nothing when it is not connected;
    *Connecting…*; *Connected*; *Reconnecting…*, with the reason of the drop when the pointer rests on it; *Failed*,
    with the first line of the reason, and the whole reason when the pointer rests on it;
  - one button, according to the state: **Connect** when it is not connected or failed, **Cancel** while it is
    connecting, **Go to** when it is connected or reconnecting;
  - the `…` button, which opens the menu of the card (`home.card-menu`); a right click on the card opens it too.
- **States**:
  - Reconnecting: the connection was lost and Datardo is trying again by itself (`connection.reconnect`). The card
    has no button of its own for it: **Reconnect** is in its menu (`connection.menu`), for a reconnecting and for a
    failed connection.
  - **Connect** and **Go to** both start `nav.switch-connection` with this connection chosen: it becomes the current
    one, its tab that was active last becomes active or its Overview opens, and it connects if it was not connected.
    A double click on the card does the same.
  - **Cancel** stops the connecting; the card is back to **Connect**.
  - A connection that fails after **Connect** stays current, and the page that was opened shows the error; back on
    Home, its card reads *Failed*.
  - A screen reader says, for a card: the name, the engine, the address, the marks and the state.
- **Uses**: `home.address`, `home.card-menu`, `nav.switch-connection`, `connection.state`, `connection.connect`,
  `connection.reconnect`, `connection.menu`, `connection.secrets`, `connection.link-redis`,
  `connection.color-presets`, `tree.exclude-from-searches`, `tree.excluded`.
- **Ported from**: *New in Datardo*. The marks **Read-only**, **SSH** and **redis-oplog** are those Mongoster writes
  beside a connection: `src/tree.ts` (`ConnectionNode`). **Excluded from searches** stands for the `excluded`
  Mongoster 0.9.0 writes beside an excluded connection in its tree (`src/tree.ts › markExcluded`); the eleven presets
  and the custom colors are those of Mongoster 0.9.0 (`src/shared/colors.ts`).

Acceptance:

- [ ] The card of Production, a red read-only MongoDB connection through an SSH tunnel, shows a red band,
  `Production`, **MongoDB**, its address, **Read-only** and **SSH**, and the button **Connect**.
- [ ] The card of a connection colored teal has a band of the token of teal in each theme; one colored `#1e90ff`, a
  band of exactly `#1e90ff`; one colored **Gray** a band unlike that of a connection with no color.
- [ ] The card of Archive, excluded from searches, shows **Excluded from searches** after its other marks; after
  **Include in searches** in its menu the mark is gone.
- [ ] No card shows a user name, a password or the options of a connection string, in its text or in what is shown
  when the pointer rests on it.
- [ ] **Connect** on Local makes Local the current connection, opens its Overview tab when it has no tab, and
  connects it.
- [ ] While Local is connecting its card shows *Connecting…* and **Cancel**; **Cancel** gives **Connect** back.
- [ ] The card of a connected connection shows *Connected*, its version and **Go to**; **Go to** makes its last
  active tab active.
- [ ] The card of a connection whose connecting failed shows *Failed*, the first line of the reason and **Connect**;
  its menu has **Reconnect**.
- [ ] The card of a connection that was lost shows *Reconnecting…* and **Go to**, and no latency; when the attempts
  end it shows *Failed* and **Connect**.
- [ ] A MongoDB connection linked to a Redis connection shows **redis-oplog**; the Redis connection does not.

### `home.address` — The address of a connection, without credentials

What a card shows for where a connection leads: enough to tell two connections apart, and nothing that is secret.

- **Kind**: Derivation
- **Engine**: Any
- **Function**: `core/features/src/home/address.rs › address(connection)`
- **Inputs**: what the connection area keeps beside the connection for showing it: its hosts, each as it was
  written (a name or an address, and a port if one was written), as `connection.string-secrets` reads them, so that
  they hold nothing of the user and the password whatever the password holds, or none when the connection string has
  no hosts to show (`connection.save`); whether it is an SRV name; and the host of its SSH tunnel if it has one. Not
  the connection string: this never reads the secret storage.
- **Output**: one line of text.
- **Rules**:
  1. One host: the host, and `:` and the port when a port was written. No default port is added.
  2. An SRV name: the name alone.
  3. Several hosts: the first, as in rule 1, then a space and `+<n>`, the number of the others.
  4. An IPv6 address keeps its brackets.
  5. With an SSH tunnel: the line is followed by ` via ` and the host of the SSH server, without its user or port.
  6. Never in it: the scheme, a user, a password, a database, an option.
  7. No hosts: the address is empty, also with an SSH tunnel, and the card shows no address *(Datardo's choice)*.
- **Invariants**: the result holds no character of the user name or of the password; two connections with the same
  hosts and the same tunnel have the same address, whatever their credentials.
- **Worked examples** (the connection string the user typed → the address shown):
  - `mongodb://app:s3cret@db1.example.com:27017,db2.example.com:27017,db3.example.com:27017/shop?replicaSet=rs0` →
    `db1.example.com:27017 +2`
  - `mongodb+srv://app:s3cret@cluster0.ab12c.mongodb.net/shop` → `cluster0.ab12c.mongodb.net`
  - `mongodb://localhost` → `localhost`
  - `mongodb://[::1]:27017` → `[::1]:27017`
  - `redis://:s3cret@localhost:6379/2` → `localhost:6379`
  - `rediss://default:s3cret@cache.example.com:6380` → `cache.example.com:6380`
  - `mongodb://10.0.0.5:27017`, through an SSH tunnel to `deploy@bastion.example.com:2222` → `10.0.0.5:27017 via
    bastion.example.com`
  - `mongodb://u:pa/ss@h:27017`, a password with a `/` that was not percent-encoded → `h:27017` *(differs)*
  - `mongodb://ada:p@ss@db1:27017,db2:27017/app` → `db1:27017 +1`
  - `redis://:p@ss@cache:6379` → `cache:6379`
  - `mongodb://u:p@h:port`, no hosts to show → an empty address *(differs)*
- **Uses**: `connection.secrets`, for what must not be read; `connection.string-secrets`, `connection.save`, for the
  hosts kept.
- **Ported from**: *New in Datardo*. The hosts without any part of a password come from Mongoster 0.11.0's default
  name of a connection (`src/shared/connectionsFile.ts › hostOf`).
- **Differs**: (M44) the hosts kept beside a MongoDB connection whose password has a `/` in it are the text before
  that `/`, which the card shows as its address: `mongodb://u:pa/ss@h:27017` shows `u:pa`; and hosts that are not a
  list of hosts are shown as they were written.

Acceptance:

- [ ] Each worked example above gives exactly that line.
- [ ] Building the address of a connection asks nothing of the secret storage.
- [ ] Resting the pointer on `db1.example.com:27017 +2` shows the three hosts, one for each line, and nothing else.
- [ ] Two connections to `localhost:27017` with different users show the same address.
- [ ] No card shows a character of a password, whatever it holds: saved with `mongodb://u:pa/ss@h:27017`, the card
  shows `h:27017`, and nothing of `pa/ss` is in its text or its tooltip *(differs)*.

### `home.filter` — Filter the cards by text and by engine

Narrows the cards to the connections that are looked for.

- **Kind**: Derivation
- **Engine**: Any
- **Function**: `core/features/src/home/filter.rs › filter_connections(typed, engine, connections)`
- **Entry points**: the filter field and the engines **All**, **MongoDB**, **Redis** in the first row of Home
  (`@home`); `Ctrl+F` with the focus in Home puts the focus in the field; `Esc` in the field empties it.
- **Inputs**: the text of the field; the engine chosen; the saved connections, each with its name, its folder, its
  engine and its address (`home.address`).
- **Output**: the connections whose cards are shown; for each engine, the number beside its name.
- **Rules**:
  - The text is split at spaces into words. A connection passes when every word is found in its name, in the name of
    its folder or in its address, without regard to case or to accents. An empty text lets every connection pass.
  - The engine: **All** lets every connection pass, **MongoDB** and **Redis** only those of that engine.
  - A connection is shown when it passes both.
  - Beside each engine is the number of connections that pass the text: **All 7**, **MongoDB 5**, **Redis 2**.
  - The three engines are shown only when the saved connections are not all of one engine.
  - The engine chosen is remembered across starts; the text is not.
  - The filter never changes the order of the cards (`home.connections`).
- **Worked examples**. The connections: Local (MongoDB, no folder, `localhost:27017`), Cache local (Redis, no folder,
  `localhost:6379`), Staging (MongoDB, folder `Dev`, `staging.example.com:27017`), Production (MongoDB, folder
  `Live`, `db1.example.com:27017 +2`), Cache production (Redis, folder `Live`, `cache.example.com:6380`).
  - no text, **All** → the five; **All 5**, **MongoDB 3**, **Redis 2**
  - no text, **Redis** → Cache local, Cache production
  - `local`, **All** → Local, Cache local (both by their names and by `localhost`); **All 2**, **MongoDB 1**, **Redis
    1**
  - `live`, **All** → Production, Cache production (by their folder)
  - `live cache`, **All** → Cache production
  - `example`, **MongoDB** → Staging, Production
  - `6380`, **All** → Cache production
  - `zz`, **All** → none; **All 0**, **MongoDB 0**, **Redis 0**
- **Uses**: `home.address`, `home.connections`.
- **Ported from**: *New in Datardo*.

Acceptance:

- [ ] Each worked example above shows exactly those cards and those numbers.
- [ ] `LOCAL` gives the same cards as `local`.
- [ ] With only MongoDB connections saved, the row shows the field and no engine.
- [ ] Choosing **Redis**, quitting and starting again shows Home with **Redis** chosen and an empty field.
- [ ] `Esc` in the field empties it and every card of the chosen engine is back.
- [ ] A text that matches the user name of a connection string, and nothing else, shows no card.

### `home.card-menu` — The menu of a connection

Where the menu of a connection opens on Home. Its entries are not Home's: they are those of the connection area,
the same wherever a connection is shown.

- **Kind**: View
- **Engine**: Any
- **Function**: `src/features/home/card-menu.ts › view(state)`
- **Entry points**: the `…` button of a card and a right click on the card (`@home`); `Shift+F10` or the menu key
  with the focus on a card.
- **Shows**: the entries of `connection.menu`, in its order, with its wording and its lines between the groups, for
  the connection of the card. Home adds no entry and leaves none out.
- **States**:
  - The menu opens beside the `…` button, or where the pointer is for a right click; the card stays marked while it
    is open. The arrows move, `Enter` chooses, `Esc` closes and gives the focus back to the card.
  - Opening the menu does not make the connection the current one, and neither does choosing an entry: **Connect** in
    the menu connects and leaves Home active, which is the way to connect several connections from Home. Going to a
    connection is the button of its card (`home.card`).
  - What each entry asks, confirms and refuses is on the card of its feature.
  - The connection island and the connection switcher open the same menu from their own controls
    (`nav.connection-island`, `nav.switch-connection`).
- **Uses**: `connection.menu`, `home.card`, `connection.cut`, `connection.copy`, `connection.paste`.
- **Ported from**: *New in Datardo*. Mongoster's context menu of a connection is ported by the card that holds the
  entries, `connection.menu`.
- **Differs**: (M49) the menu has no **Cut**, **Copy** or **Paste**, since `connection.menu` has none yet.

Acceptance:

- [ ] The `…` of a card, a right click on the card and `Shift+F10` with the focus on it open the same menu.
- [ ] Its entries, their order and their wording are those of `connection.menu`: on a connection that is not
  connected it starts with **Connect** and **Open overview**, and it has no **Go to**.
- [ ] **Connect** in the menu connects the connection and leaves Home active, with the same current connection as
  before.
- [ ] The menu of a failed connection has **Reconnect**, which starts `connection.reconnect`.
- [ ] `Esc` closes the menu, runs nothing and puts the focus back on the card.
- [ ] The menu of a card has **Cut** and **Copy** after **Open overview**, and, with a connection on the clipboard,
  **Paste**, which pastes on the card's connection: with Production copied, **Paste** in the menu of Staging, in
  `Dev`, makes `Production copy` in `Dev` *(differs)*.
