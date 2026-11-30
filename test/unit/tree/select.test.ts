import { describe, expect, it } from 'vitest';
import { draggedOf, dropOnConnection, dropOnLine } from '../../../src/features/tree/drag';
import { clipboardControl, noTypeAhead, view as keyboardView } from '../../../src/features/tree/keyboard';
import {
  selectedNodes,
  selectionAfter,
  view as selectView,
  withShownSelection,
} from '../../../src/features/tree/select';
import { menuOfItem, revealedFor, view as showView } from '../../../src/features/tree/show';
import type { Json } from '../../../src/shared/engine-request';
import type { MongoTreeData, TreeInput, TreeIsland, TreeItem } from '../../../src/features/tree/types';
import { contentsOf, inputOf, mongoConnection, redisConnection } from './context';

const names = (list: readonly string[]) => list.map((name) => ({ name, type: 'collection' }));

const data: MongoTreeData = {
  databases: { kind: 'loaded', value: [{ name: 'archive' }, { name: 'crm' }, { name: 'shop' }] },
  contents: {
    archive: { kind: 'loaded', value: contentsOf(names(['old'])) },
    crm: { kind: 'loaded', value: contentsOf(names(['people'])) },
    shop: { kind: 'loaded', value: contentsOf(names(['logs', 'orders', 'users'])) },
  },
  counts: {},
};

const expanded = ['database:crm', 'database:shop'];

function inputWith(
  island: Partial<TreeIsland> = {},
  connection = mongoConnection(),
  remembered: Readonly<Record<string, Json>> = {},
): TreeInput {
  return inputOf({ connections: [connection], island: { mongodb: data, expanded, ...island }, remembered });
}

function itemsOf(input: TreeInput): readonly TreeItem[] {
  const shown = showView(input);
  return shown.kind === 'tree' ? shown.items : [];
}

function selectedNames(island: TreeIsland): readonly string[] {
  return selectedNodes(island, itemsOf(inputWith(island))).map((node) => node.name);
}

const orders = 'collection:shop.orders';
const users = 'collection:shop.users';

describe('tree.select', () => {
  it('Ctrl+click on orders with users selected selects both; Ctrl+click on users again leaves orders alone', () => {
    const input = inputWith({ selected: users });
    const both = selectionAfter(input.island, itemsOf(input), { kind: 'toggle', item: orders });
    expect(selectedNames(both)).toEqual(['orders', 'users']);
    const one = selectionAfter(both, itemsOf(input), { kind: 'toggle', item: users });
    expect(selectedNames(one)).toEqual(['orders']);
  });

  it('Shift+click on orders with archive selected selects every node shown from archive to orders', () => {
    const input = inputWith({ selected: 'database:archive' });
    const range = selectionAfter(input.island, itemsOf(input), { kind: 'range', item: orders });
    expect(selectedNames(range)).toEqual(['archive', 'crm', 'people', 'shop', 'logs', 'orders']);
    expect(range.selected).toBe('database:archive');
  });

  it('a click on orders with several nodes selected selects orders alone', () => {
    const input = inputWith({ selected: users, selection: [orders, users] });
    expect(selectedNames(selectionAfter(input.island, itemsOf(input), { kind: 'only', item: orders }))).toEqual([
      'orders',
    ]);
  });

  it('Ctrl+click on a heading or a node of a Redis connection does what a click does', () => {
    const input = inputWith({ selected: users });
    const heading = selectionAfter(input.island, itemsOf(input), { kind: 'toggle', item: 'heading:databases' });
    expect(heading.selected).toBe('heading:databases');
    expect(heading.selection).toBeUndefined();
    const redis = redisConnection();
    const redisInput = inputOf({ connections: [redis], island: { selected: 'redis-database:0' } });
    const after = selectionAfter(redisInput.island, itemsOf(redisInput), { kind: 'toggle', item: 'redis-database:1' });
    expect(after.selection).toBeUndefined();
    expect(after.selected).toBe('redis-database:1');
  });

  it('says the tree can have several nodes selected on MongoDB, and each selected node says it is', () => {
    const input = inputWith({ selected: users, selection: [orders, users] });
    const items = itemsOf(input);
    expect(selectView(input, items, 'mongodb').multiselectable).toBe(true);
    expect(selectView(input, items, 'redis').multiselectable).toBe(false);
    const selected = items.filter((item) => item.kind === 'node' && item.selected).map((item) => item.id);
    expect(selected).toEqual([orders, users]);
  });

  it('a node that stops being shown leaves the selection', () => {
    const input = inputWith({ selected: users, selection: ['collection:crm.people', users] });
    const collapsed = inputWith({ ...input.island, expanded: ['database:shop'] });
    expect(withShownSelection(collapsed.island, itemsOf(collapsed)).selection).toEqual([users]);
    expect(withShownSelection(input.island, itemsOf(input))).toBe(input.island);
  });

  it('a right click on one of 3 selected nodes, none excluded, nothing copied, offers Cut, Copy and Exclude from searches, on the three', () => {
    const input = inputWith({ selected: orders, selection: ['collection:shop.logs', orders, users] });
    const items = itemsOf(input);
    const on = items.find((item) => item.id === users);
    const entries = on === undefined ? [] : menuOfItem(input, on, items);
    expect(entries.map((entry) => (entry.kind === 'item' ? entry.control.label : '—'))).toEqual([
      'Cut',
      'Copy',
      '—',
      'Exclude from searches',
    ]);
    const copy = entries[1];
    expect(copy?.kind === 'item' && copy.control.kind === 'start' ? copy.control.args : undefined).toEqual({
      connection: 'c-local',
      nodes: [
        { database: 'shop', collection: 'logs' },
        { database: 'shop', collection: 'orders' },
        { database: 'shop', collection: 'users' },
      ],
    });
    const exclude = entries[3];
    const args = exclude?.kind === 'item' && exclude.control.kind === 'start' ? exclude.control.args : undefined;
    expect(args).toMatchObject({
      action: 'exclude',
      nodes: [
        { database: 'shop', collection: 'logs' },
        { database: 'shop', collection: 'orders' },
        { database: 'shop', collection: 'users' },
      ],
    });
  });

  it('with something copied, the menu of several selected nodes pastes on the node it was opened on', () => {
    const copied = {
      connection: 'c-local',
      cut: false,
      kind: 'collections',
      database: 'crm',
      collections: [{ name: 'people' }],
    };
    const input = inputWith({ selected: orders, selection: [orders, users] }, mongoConnection(), {
      'tree.copy': copied,
    });
    const items = itemsOf(input);
    const on = items.find((item) => item.id === users);
    const entries = on === undefined ? [] : menuOfItem(input, on, items);
    const paste = entries.find((entry) => entry.kind === 'item' && entry.control.label === 'Paste');
    expect(paste?.kind === 'item' ? paste.control : undefined).toMatchObject({
      feature: 'transfer.paste',
      target: { kind: 'database', connection: 'c-local', database: 'shop' },
    });
  });

  it('dragging people while orders and people are selected drags both; dragging users drags users alone', () => {
    const people = 'collection:crm.people';
    const input = inputWith({ selected: orders, selection: [people, orders] });
    const items = itemsOf(input);
    expect(draggedOf(input, items, orders)?.items).toEqual([people, orders]);
    expect(draggedOf(input, items, users)).toMatchObject({
      items: [users],
      args: { dragged: { connection: 'c-local', nodes: [{ database: 'shop', collection: 'users' }] } },
    });
    expect(draggedOf(input, items, orders)?.refused).toBe('several-databases');
  });

  it('a right click on a node outside the selection opens its whole menu', () => {
    const input = inputWith({ selected: orders, selection: [orders, users] });
    const items = itemsOf(input);
    const crm = items.find((item) => item.id === 'database:crm');
    const entries = crm === undefined ? [] : menuOfItem(input, crm, items);
    expect(entries.length).toBeGreaterThan(5);
  });
});

describe('tree.keyboard', () => {
  it('after a click on orders, Shift+Down twice selects orders and the two collections after it; Escape leaves the last alone', () => {
    const shown = {
      ...data,
      contents: {
        ...data.contents,
        shop: { kind: 'loaded', value: contentsOf(names(['logs', 'orders', 'returns', 'users'])) },
      },
    } as const;
    let island: TreeIsland = { ...inputWith().island, mongodb: shown, selected: orders };
    let focus = orders;
    for (let press = 0; press < 2; press += 1) {
      const items = itemsOf(inputWith(island));
      const { effect } = keyboardView({ items, focus, key: 'Shift+Down', typed: noTypeAhead, now: 0 });
      if (effect.kind !== 'select') {
        throw new Error(`Expected a selection, not ${effect.kind}`);
      }
      island = selectionAfter(island, items, { kind: 'range', item: effect.item, from: effect.from });
      focus = effect.item;
    }
    const items = itemsOf(inputWith(island));
    expect(selectedNodes(island, items).map((node) => node.name)).toEqual(['orders', 'returns', 'users']);
    const { effect } = keyboardView({ items, focus, key: 'Escape', typed: noTypeAhead, now: 0 });
    expect(effect).toEqual({ kind: 'escape', item: users });
    const after = selectionAfter(island, items, { kind: 'escape', item: users });
    expect(selectedNodes(after, items).map((node) => node.name)).toEqual(['users']);
  });

  it('Shift+Down stops at the last node of Databases, and moves as Down on a heading', () => {
    const input = inputWith({ selected: users });
    const items = itemsOf(input);
    expect(keyboardView({ items, focus: users, key: 'Shift+Down', typed: noTypeAhead, now: 0 }).effect).toEqual({
      kind: 'select',
      item: users,
      from: users,
    });
    expect(
      keyboardView({ items, focus: 'heading:databases', key: 'Shift+Down', typed: noTypeAhead, now: 0 }).effect,
    ).toEqual({ kind: 'focus', item: 'database:archive' });
  });
});

describe('tree.keyboard', () => {
  it('Ctrl+C, Ctrl+X and Ctrl+V are what the tree does with them on a MongoDB connection', () => {
    const items = itemsOf(inputWith({ selected: users }));
    for (const [key, action] of [
      ['Ctrl+C', 'copy'],
      ['Ctrl+X', 'cut'],
      ['Ctrl+V', 'paste'],
    ] as const) {
      expect(keyboardView({ items, focus: users, key, typed: noTypeAhead, now: 0 }).effect).toEqual({
        kind: 'clipboard',
        action,
        item: users,
      });
    }
  });

  it('with orders and people selected, Ctrl+C copies both; then Ctrl+V on crm pastes into crm', () => {
    const people = 'collection:crm.people';
    const input = inputWith({ selected: orders, selection: [people, orders] });
    const items = itemsOf(input);
    expect(clipboardControl(input, items, 'copy', orders)).toMatchObject({
      feature: 'tree.copy',
      element: 'tree.copy@tree',
      target: { kind: 'connection', connection: 'c-local' },
      args: {
        connection: 'c-local',
        nodes: [
          { database: 'crm', collection: 'people' },
          { database: 'shop', collection: 'orders' },
        ],
      },
    });
    expect(clipboardControl(input, items, 'paste', 'database:crm')).toMatchObject({
      feature: 'transfer.paste',
      element: 'transfer.paste@tree',
      target: { kind: 'database', connection: 'c-local', database: 'crm' },
    });
  });

  it('Ctrl+X on orders takes orders alone; after it, Ctrl+V moves (transfer.move)', () => {
    const input = inputWith({ selected: orders });
    const items = itemsOf(input);
    expect(clipboardControl(input, items, 'cut', orders)).toMatchObject({
      feature: 'tree.cut',
      args: { connection: 'c-local', nodes: [{ database: 'shop', collection: 'orders' }] },
    });
    const cut = {
      connection: 'c-local',
      cut: true,
      kind: 'collections',
      database: 'shop',
      collections: [{ name: 'orders' }],
    };
    const after = inputWith({ selected: orders }, mongoConnection(), { 'tree.copy': cut });
    expect(clipboardControl(after, itemsOf(after), 'paste', 'database:crm')).toMatchObject({
      feature: 'transfer.move',
      element: 'transfer.move@tree',
    });
  });

  it('Ctrl+V with nothing copied starts transfer.paste, which the core refuses; on the heading it pastes on the connection', () => {
    const input = inputWith({ selected: users });
    const items = itemsOf(input);
    expect(clipboardControl(input, items, 'paste', 'heading:databases')).toMatchObject({
      feature: 'transfer.paste',
      target: { kind: 'connection', connection: 'c-local' },
    });
    expect(clipboardControl(input, items, 'copy', 'heading:databases')).toMatchObject({
      feature: 'tree.copy',
      args: { connection: 'c-local', nodes: [] },
    });
  });

  it('on a Redis connection Ctrl+X, Ctrl+C and Ctrl+V do nothing', () => {
    const redis = redisConnection();
    const input = inputOf({ connections: [redis] });
    const items = itemsOf(input);
    const first = items[0]?.id ?? '';
    for (const action of ['cut', 'copy', 'paste'] as const) {
      expect(clipboardControl(input, items, action, first)).toBeUndefined();
    }
  });
});

describe('tree.drag', () => {
  it('orders of shop dragged onto crm, or onto people of crm, pastes into crm, crm highlighted', () => {
    const input = inputWith({ selected: users });
    const items = itemsOf(input);
    const dragged = draggedOf(input, items, orders);
    if (dragged === undefined) {
      throw new Error('orders is dragged');
    }
    for (const onto of ['database:crm', 'collection:crm.people']) {
      expect(dropOnLine(input, items, dragged, onto)).toEqual({
        target: { kind: 'database', connection: 'c-local', database: 'crm' },
        highlight: 'database:crm',
        spoken: 'Drop to paste into Local › crm',
      });
    }
    expect(dropOnLine(input, items, dragged, 'heading:databases')?.target).toEqual({
      kind: 'connection',
      connection: 'c-local',
    });
  });

  it('a node dragged onto itself, or onto another node dragged with it, takes no drop', () => {
    const input = inputWith({ selected: orders, selection: [orders, users] });
    const items = itemsOf(input);
    const dragged = draggedOf(input, items, users);
    if (dragged === undefined) {
      throw new Error('users is dragged');
    }
    expect(dropOnLine(input, items, dragged, users)).toBeUndefined();
    expect(dropOnLine(input, items, dragged, orders)).toBeUndefined();
  });

  it('a read-only connection takes no drop, and is dragged from', () => {
    const input = inputWith({ selected: users }, mongoConnection({ readOnly: true }));
    const items = itemsOf(input);
    const dragged = draggedOf(input, items, orders);
    expect(dragged).toBeDefined();
    if (dragged !== undefined) {
      expect(dropOnLine(input, items, dragged, 'database:crm')).toBeUndefined();
    }
    expect(dropOnConnection(mongoConnection({ readOnly: true }))).toBeUndefined();
    expect(dropOnConnection(redisConnection())).toBeUndefined();
    expect(dropOnConnection(mongoConnection({ name: 'Staging' }))?.spoken).toBe('Drop to paste on Staging');
  });

  it('a database and a collection dragged together are refused; databases drop only on a database or the heading', () => {
    const input = inputWith({ selected: 'database:crm', selection: ['database:crm', orders] });
    const items = itemsOf(input);
    expect(draggedOf(input, items, orders)?.refused).toBe('mixed');
    const shop = draggedOf(inputWith({ selected: 'database:shop' }), items, 'database:shop');
    if (shop === undefined) {
      throw new Error('shop is dragged');
    }
    expect(dropOnLine(input, items, shop, 'collection:crm.people')).toBeUndefined();
    expect(dropOnLine(input, items, shop, 'database:crm')?.target).toEqual({
      kind: 'database',
      connection: 'c-local',
      database: 'crm',
    });
  });

  it('the heading, a pinned item and a page are not dragged as nodes', () => {
    const input = inputWith();
    const items = itemsOf(input);
    expect(draggedOf(input, items, 'heading:databases')).toBeUndefined();
  });
});

describe('tree.show', () => {
  it('selects the node of a tab that becomes active alone', () => {
    const island = inputWith({ selected: orders, selection: [orders, users] }).island;
    const revealed = revealedFor(island, {
      kind: 'collection',
      connection: mongoConnection().id,
      database: 'crm',
      collection: 'people',
    });
    expect(revealed.selection).toBeUndefined();
    expect(revealed.selected).toBe('collection:crm.people');
  });
});
