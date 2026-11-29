import { describe, expect, it } from 'vitest';
import { exclusionTitle, isOffered } from '../../../src/features/tree/commands';
import { view as menuView } from '../../../src/features/tree/menu-mongodb';
import { view as redisMenu } from '../../../src/features/tree/menu-redis';
import type { NodeRef } from '../../../src/features/tree/types';
import type { ConnectionView } from '../../../src/shared/connection';
import type { Json } from '../../../src/shared/engine-request';
import { tabId } from '../../../src/shared/ids';
import type { AppState } from '../../../src/shared/state';
import type { TabShows } from '../../../src/shared/state/tabs';
import { inputOf, mongoConnection, redisConnection, stateOf } from './context';

function labels(connection: ConnectionView, node: NodeRef): readonly string[] {
  return menuView(inputOf({ connections: [connection] }), node).flatMap((entry) =>
    entry.kind === 'item' ? [entry.control.label] : [],
  );
}

function argsOf(connection: ConnectionView, node: NodeRef, label: string): Json | undefined {
  const found = menuView(inputOf({ connections: [connection] }), node).find(
    (entry) => entry.kind === 'item' && entry.control.label === label,
  );
  return found?.kind === 'item' && found.control.kind === 'start' ? found.control.args : undefined;
}

const local = mongoConnection();
const logs: NodeRef = {
  kind: 'collection',
  database: 'shop',
  name: 'logs',
  collectionKind: 'collection',
  system: false,
};
const old: NodeRef = {
  kind: 'collection',
  database: 'archive',
  name: 'old',
  collectionKind: 'collection',
  system: false,
};
const archive: NodeRef = { kind: 'database', database: 'archive' };

function withTab(connection: ConnectionView, shows: TabShows): AppState {
  const state = stateOf({ connections: [connection] });
  const id = tabId('t-1');
  return { ...state, tabs: { ...state.tabs, tabs: [{ id, shows, loaded: true, lastActive: 0 }], active: id } };
}

describe('tree.exclude-from-searches', () => {
  it('Exclude from searches on shop.logs starts it on shop.logs; once excluded it offers Include in searches alone', () => {
    expect(argsOf(local, logs, 'Exclude from searches')).toEqual({
      connection: local.id,
      action: 'exclude',
      nodes: [{ database: 'shop', collection: 'logs' }],
    });
    const excluded = mongoConnection({ exclusions: ['shop.logs'] });
    expect(labels(excluded, logs)).toContain('Include in searches');
    expect(labels(excluded, logs)).not.toContain('Exclude from searches');
  });

  it('offers the entries on a read-only connection', () => {
    expect(labels(mongoConnection({ readOnly: true }), logs)).toContain('Exclude from searches');
  });

  it('from Go to, is offered on the collection of the active tab, as Include in searches when it is excluded', () => {
    const shows = { kind: 'collection', connection: local.id, database: 'shop', collection: 'logs' } as const;
    const state = withTab(local, shows);
    expect(isOffered(state, 'tree.exclude-from-searches')).toBe(true);
    expect(exclusionTitle(state)).toBe('Exclude from searches');
    const excluded = mongoConnection({ exclusions: ['shop.logs'] });
    expect(exclusionTitle(withTab(excluded, shows))).toBe('Include in searches');
    expect(isOffered(stateOf({ connections: [local] }), 'tree.exclude-from-searches')).toBe(false);
  });

  it('gives a Redis database and a namespace neither entry', () => {
    const cache = redisConnection();
    const input = inputOf({ connections: [cache] });
    const entries = [
      ...redisMenu(input, { kind: 'redis-database', database: 0 }),
      ...redisMenu(input, {
        kind: 'namespace',
        database: 0,
        prefix: 'orders:',
        prefixHex: '6f72646572733a',
        pattern: 'orders:*',
      }),
    ].flatMap((entry) => (entry.kind === 'item' ? [entry.control.label] : []));
    expect(entries).not.toContain('Exclude from searches');
    expect(entries).not.toContain('Include in searches');
  });
});

describe('tree.menu-mongodb', () => {
  it('offers Include in searches on a node with an entry of its own, Exclude from searches on a collection of an excluded database, also read-only', () => {
    const excluded = mongoConnection({ exclusions: ['archive'], readOnly: true });
    expect(labels(excluded, archive)).toContain('Include in searches');
    expect(labels(excluded, archive)).not.toContain('Exclude from searches');
    expect(labels(excluded, old)).toContain('Exclude from searches');
    expect(labels(excluded, old)).not.toContain('Include in searches');
  });
});
