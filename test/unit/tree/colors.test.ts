import { describe, expect, it } from 'vitest';
import {
  colorOf,
  droppedColors,
  iconColor,
  renamedColors,
  sharedColor,
  withColor,
} from '../../../src/features/tree/color-of';
import { contentsOf } from '../../../src/features/tree/list-collections';
import { view as mongodbView } from '../../../src/features/tree/mongodb';
import { view as pinnedView } from '../../../src/features/tree/pinned';
import { view as redisView } from '../../../src/features/tree/redis';
import { afterPage, freshScan } from '../../../src/features/tree/scan-namespaces';
import { isOffered } from '../../../src/features/tree/commands';
import { colorMapOf } from '../../../src/shared/color';
import type { ConnectionView } from '../../../src/shared/connection';
import type { AppState } from '../../../src/shared/state';
import { tabId } from '../../../src/shared/ids';
import type { TabShows } from '../../../src/shared/state/tabs';
import { bytes, inputOf, mongoConnection, nodesOf, redisConnection, stateOf } from './context';

/** Local, red, with the maps of the worked examples. */
const local = mongoConnection({
  color: 'red',
  databaseColors: { shop: 'teal', archive: 'none' },
  collectionColors: { 'shop.orders': '#1e90ff', 'shop.logs': 'none', 'media.fs.files': 'pink' },
});
const cache = redisConnection({ databaseColors: { '3': 'green' } });

function stateWithTab(connection: ConnectionView, shows?: TabShows): AppState {
  const state = stateOf({ connections: [connection] });
  const id = tabId('t-1');
  return shows === undefined
    ? state
    : { ...state, tabs: { ...state.tabs, tabs: [{ id, shows, loaded: true, lastActive: 0 }], active: id } };
}

describe('tree.color-of', () => {
  it('gives the worked examples on Local', () => {
    const examples = [
      [{ kind: 'collection', database: 'shop', collection: 'orders' }, '#1e90ff', 'collection', '#1e90ff'],
      [{ kind: 'collection', database: 'shop', collection: 'users' }, 'teal', 'database', 'teal'],
      [{ kind: 'collection', database: 'shop', collection: 'logs' }, undefined, 'collection', undefined],
      [{ kind: 'database', database: 'shop' }, 'teal', 'database', 'teal'],
      [{ kind: 'collection', database: 'crm', collection: 'users' }, 'red', 'connection', undefined],
      [{ kind: 'database', database: 'crm' }, 'red', 'connection', undefined],
      [{ kind: 'collection', database: 'archive', collection: 'old' }, undefined, 'database', undefined],
      [{ kind: 'bucket', database: 'media', bucket: 'fs' }, 'pink', 'collection', 'pink'],
      [{ kind: 'collection', database: 'media', collection: 'fs.chunks' }, 'red', 'connection', undefined],
    ] as const;
    for (const [target, color, from, icon] of examples) {
      expect(colorOf(local, target), JSON.stringify(target)).toEqual({
        ...(color === undefined ? {} : { color }),
        from,
      });
      expect(iconColor(local, target), JSON.stringify(target)).toBe(icon);
    }
  });

  it('moves the entry of a renamed collection, and leaves the map as it is when there is none', () => {
    const colors = local.collectionColors;
    const renamed = renamedColors(colors, 'shop', 'orders', 'orders_2024');
    expect(renamed?.['shop.orders_2024']).toBe('#1e90ff');
    expect(renamed?.['shop.orders']).toBeUndefined();
    expect(renamedColors(colors, 'shop', 'users', 'clients')).toBe(colors);
  });

  it('forgets the entries of a dropped bucket and database, and leaves out a map left empty', () => {
    const bucket = droppedColors(local, { kind: 'bucket', database: 'media', bucket: 'fs' });
    expect(bucket.collectionColors?.['media.fs.files']).toBeUndefined();
    const shop = droppedColors(local, { kind: 'database', database: 'shop' });
    expect(shop.databaseColors).toEqual({ archive: 'none' });
    expect(shop.collectionColors).toEqual({ 'media.fs.files': 'pink' });
    const archive = droppedColors(shop, { kind: 'database', database: 'archive' });
    expect(archive.databaseColors).toBeUndefined();
    const unchanged = droppedColors(local, { kind: 'collection', database: 'crm', collection: 'users' });
    expect(unchanged.collectionColors).toBe(local.collectionColors);
    expect(unchanged.databaseColors).toBe(local.databaseColors);
  });

  it('sets an entry, removes it, and leaves out a map left empty', () => {
    expect(withColor(undefined, 'shop.orders', 'teal')).toEqual({ 'shop.orders': 'teal' });
    expect(withColor({ 'shop.orders': 'teal' }, 'shop.orders', undefined)).toBeUndefined();
    const colors = { shop: 'teal' } as const;
    expect(withColor(colors, 'shop', 'teal')).toBe(colors);
  });

  it('gives a Redis database, its namespaces and keys the color of its number', () => {
    expect(colorOf(cache, { kind: 'database', database: 3 })).toEqual({ color: 'green', from: 'database' });
    expect(colorOf(cache, { kind: 'database', database: 0 })).toEqual({ from: 'connection' });
  });

  it('keeps only the entries of a valid key and color when it reads the maps', () => {
    expect(colorMapOf({ 'a.b': 'red', shop: 'lime' }, 'databases')).toBeUndefined();
    expect(colorMapOf({ orders: 'red', 'shop.orders': '#ABC' }, 'collections')).toEqual({ 'shop.orders': '#aabbcc' });
    expect(colorMapOf({ shop: 'none', '3': 'Green' }, 'databases')).toEqual({ shop: 'none', '3': 'green' });
  });

  it('gives a comparison the color both sides share, or the only one there is, or none', () => {
    expect(sharedColor(['teal', 'teal'])).toBe('teal');
    expect(sharedColor(['teal', undefined])).toBe('teal');
    expect(sharedColor(['teal', 'pink'])).toBeUndefined();
    expect(sharedColor([])).toBeUndefined();
  });
});

describe('tree.mongodb', () => {
  it('draws the icons of shop teal, orders #1e90ff, users teal, logs plain and crm plain; no name changes color', () => {
    const connection = mongoConnection({
      color: 'red',
      databaseColors: { shop: 'teal' },
      collectionColors: { 'shop.orders': '#1e90ff', 'shop.logs': 'none' },
    });
    const contents = contentsOf([
      { name: 'orders', type: 'collection' },
      { name: 'users', type: 'collection' },
      { name: 'logs', type: 'collection' },
      { name: 'fs.files', type: 'collection' },
      { name: 'fs.chunks', type: 'collection' },
    ]);
    const island = {
      mongodb: {
        databases: { kind: 'loaded', value: [{ name: 'crm' }, { name: 'shop' }] },
        contents: {
          shop: { kind: 'loaded', value: contents },
          crm: { kind: 'loaded', value: contentsOf([{ name: 'users', type: 'collection' }]) },
        },
        counts: {},
      },
      expanded: ['database:shop', 'database:crm'],
    } as const;
    const nodes = nodesOf(mongodbView(inputOf({ connections: [connection], island }), connection));
    const colors = Object.fromEntries(nodes.map((node) => [node.id, node.color ?? 'plain']));
    expect(colors).toMatchObject({
      'database:shop': 'teal',
      'database:crm': 'plain',
    });
    const byName = (parent: string, name: string): string =>
      nodes.find((node) => node.parent === parent && node.name === name)?.color ?? 'plain';
    expect(byName('database:shop', 'orders')).toBe('#1e90ff');
    expect(byName('database:shop', 'users')).toBe('teal');
    expect(byName('database:shop', 'logs')).toBe('plain');
    expect(byName('database:shop', 'fs')).toBe('teal');
    expect(byName('database:crm', 'users')).toBe('plain');
  });
});

describe('tree.redis', () => {
  it('draws db3 and its namespaces green on a red connection, and db0 and its namespaces plain', () => {
    const connection = redisConnection({ color: 'red', databaseColors: { '3': 'green' } });
    const databases = Array.from({ length: 16 }, (_, number) => ({
      number,
      keys: number === 0 || number === 3 ? 2 : 0,
      expires: 0,
      averageTtlMs: 0,
    }));
    const scan = {
      scan: { ...afterPage(freshScan, { cursor: '0', keys: bytes('orders:1', 'orders:2') }), ended: 'whole' as const },
    };
    const island = {
      redis: { databases: { kind: 'loaded', value: { count: 16, databases } }, scans: { '0': scan, '3': scan } },
      expanded: ['redis-database:0', 'redis-database:3'],
    } as const;
    const nodes = nodesOf(redisView(inputOf({ connections: [connection], island }), connection));
    const colors = nodes.map((node) => `${node.parent ?? ''}>${node.name}:${node.color ?? 'plain'}`);
    expect(colors.filter((line) => line.includes('db3') || line.startsWith('redis-database:3'))).toEqual([
      expect.stringContaining('db3:green'),
      'redis-database:3>orders:green',
    ]);
    expect(colors.filter((line) => line.includes('db0') || line.startsWith('redis-database:0'))).toEqual([
      expect.stringContaining('db0:plain'),
      'redis-database:0>orders:plain',
    ]);
  });
});

describe('tree.pinned', () => {
  it('gives a pinned collection, namespace, key and saved query the color of their node, and a page none', () => {
    const pins = [
      { kind: 'collection', database: 'shop', collection: 'orders' },
      { kind: 'collection', database: 'shop', collection: 'users' },
      { kind: 'saved-query', database: 'shop', collection: 'orders', name: 'Late' },
      { kind: 'page', page: 'monitor', title: 'Monitor' },
    ] as const;
    const nodes = pinnedView(inputOf({ connections: [local], pins }));
    expect(nodes.map((node) => node.color ?? 'plain')).toEqual(['#1e90ff', 'teal', '#1e90ff', 'plain']);
    const redisPins = [
      { kind: 'namespace', database: 3, namespace: 'orders:' },
      { kind: 'key', database: 3, keyHex: '6f72646572733a3432' },
      { kind: 'namespace', database: 0, namespace: 'orders:' },
    ] as const;
    const redisNodes = pinnedView(inputOf({ connections: [cache], pins: redisPins }));
    expect(redisNodes.map((node) => node.color ?? 'plain')).toEqual(['green', 'green', 'plain']);
  });
});

describe('tree.set-collection-color', () => {
  it('is offered from Go to with the collection tab of shop.orders active, and not without one', () => {
    const shows: TabShows = { kind: 'collection', connection: local.id, database: 'shop', collection: 'orders' };
    expect(isOffered(stateWithTab(local, shows), 'tree.set-collection-color')).toBe(true);
    expect(isOffered(stateWithTab(local), 'tree.set-collection-color')).toBe(false);
  });
});

describe('tree.set-database-color', () => {
  it('is offered from Go to on the database of the keys tab', () => {
    const readOnly = redisConnection({ readOnly: true });
    const shows: TabShows = { kind: 'keys', connection: readOnly.id, database: 3, separator: ':' };
    expect(isOffered(stateWithTab(readOnly, shows), 'tree.set-database-color')).toBe(true);
  });
});
