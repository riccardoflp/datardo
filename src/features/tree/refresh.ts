/**
 * Feature: tree.refresh
 *
 * What the island keeps of a refresh: the arguments it is started with, the reads it makes, and what each result
 * changes under its node. The core reads them (`core/features/src/tree/refresh.rs`, D84): the databases, and for each
 * database that is expanded what is under it (its collections, or the first keys of its scan from the cursor `0`),
 * then the counts of the collections listed (`tree.count`); a scan goes on call after call (`tree.scan-namespaces`).
 */
import type { EngineName, Json } from '../../shared/engine-request';
import type { ConnectionId } from '../../shared/ids';
import type { AppState } from '../../shared/state';
import { savedConnection } from '../../shared/state/connections';
import * as listDatabases from './list-databases';
import * as scanNamespaces from './scan-namespaces';
import {
  argsOf,
  idle,
  textArg,
  wholeArg,
  type DatabaseContents,
  type Loadable,
  type MongoDatabase,
  type RedisDatabases,
  type ScanState,
  type TreeIsland,
} from './types';

/** What is refreshed: the whole connection, or one database of it. */
export type RefreshScope =
  | { readonly kind: 'connection' }
  | { readonly kind: 'database'; readonly database: string }
  | { readonly kind: 'redis-database'; readonly database: number };

/** One read a refresh makes, as the window could also start it on its own. */
export interface TreeRead {
  readonly read: 'tree.list-databases' | 'tree.list-collections' | 'tree.redis-databases' | 'tree.scan-namespaces';
  readonly args: Json;
}

/** The databases of a MongoDB tree that are expanded, by the identifiers of their nodes. */
function expandedMongo(island: TreeIsland): readonly string[] {
  return island.expanded.flatMap((id) => (id.startsWith('database:') ? [id.slice('database:'.length)] : []));
}

function expandedRedis(island: TreeIsland): readonly number[] {
  return island.expanded.flatMap((id) => {
    const number = id.startsWith('redis-database:') ? Number(id.slice('redis-database:'.length)) : Number.NaN;
    return Number.isInteger(number) ? [number] : [];
  });
}

/** The arguments of a refresh of a connection's tree island: `{ connection, engine, scope, expanded, fallback }`. */
export function refreshArgs(state: AppState, island: TreeIsland, connection: ConnectionId, scope: RefreshScope): Json {
  const engine = savedConnection(state.connections, connection)?.engine ?? 'mongodb';
  const fallback = textArg(listDatabases.listDatabasesArgs(state, connection), 'fallback', 'test');
  const expanded = engine === 'mongodb' ? expandedMongo(island) : expandedRedis(island);
  const inScope = scope.kind === 'connection' ? expanded : expanded.filter((each) => each === scope.database);
  return { connection, engine, scope: scope as unknown as Json, expanded: inScope as Json, fallback };
}

/** The scope of a refresh, from its arguments or those of a control that starts it: the whole connection by default. */
export function scopeOf(args: Json): RefreshScope {
  const scope = argsOf(argsOf(args)['scope'] ?? null);
  if (scope['kind'] === 'database' && typeof scope['database'] === 'string') {
    return { kind: 'database', database: scope['database'] };
  }
  if (scope['kind'] === 'redis-database' && typeof scope['database'] === 'number') {
    return { kind: 'redis-database', database: scope['database'] };
  }
  return { kind: 'connection' };
}

function engineOf(args: Json): EngineName {
  return argsOf(args)['engine'] === 'redis' ? 'redis' : 'mongodb';
}

function expandedOf(args: Json): readonly (string | number)[] {
  const value = argsOf(args)['expanded'];
  return Array.isArray(value)
    ? value.filter((each): each is string | number => typeof each === 'string' || typeof each === 'number')
    : [];
}

/** The reads of a refresh, in order: the databases for the whole connection, then each expanded database. */
export function refreshReads(args: Json): readonly TreeRead[] {
  const connection = textArg(args, 'connection');
  const whole = scopeOf(args).kind === 'connection';
  if (engineOf(args) === 'mongodb') {
    const databases: TreeRead = {
      read: 'tree.list-databases',
      args: { connection, fallback: textArg(args, 'fallback', 'test') },
    };
    const under = expandedOf(args).map((database): TreeRead => ({
      read: 'tree.list-collections',
      args: { connection, database },
    }));
    return whole ? [databases, ...under] : under;
  }
  const databases: TreeRead = { read: 'tree.redis-databases', args: { connection } };
  const under = expandedOf(args).map((database): TreeRead => ({
    read: 'tree.scan-namespaces',
    args: { connection, database, cursor: '0' },
  }));
  return whole ? [databases, ...under] : under;
}

/** What one read of a refresh gave: its result, or the message of its failure. */
export interface RefreshedRead {
  readonly read: TreeRead;
  readonly result: Loadable<unknown>;
}

/** What a read of the tree changes in the island: the databases, what one database holds, or its scan. */
type Slot =
  | { readonly kind: 'mongo-databases' }
  | { readonly kind: 'contents'; readonly database: string }
  | { readonly kind: 'redis-databases' }
  | { readonly kind: 'scan'; readonly database: string };

function slotOf(read: TreeRead): Slot {
  switch (read.read) {
    case 'tree.list-databases':
      return { kind: 'mongo-databases' };
    case 'tree.list-collections':
      return { kind: 'contents', database: textArg(read.args, 'database') };
    case 'tree.redis-databases':
      return { kind: 'redis-databases' };
    case 'tree.scan-namespaces':
      return { kind: 'scan', database: String(wholeArg(read.args, 'database')) };
  }
}

/** A loadable being read again: what was read stays shown meanwhile. */
function reading<T>(loadable: Loadable<T> | undefined, now: number): Loadable<T> {
  const previous =
    loadable?.kind === 'loaded' ? loadable.value : loadable?.kind === 'loading' ? loadable.previous : undefined;
  return previous === undefined ? { kind: 'loading', since: now } : { kind: 'loading', since: now, previous };
}

/** A loadable whose read did not end with a result: failed with the message, or back to what was shown before. */
function unread<T>(loadable: Loadable<T> | undefined, message: string | undefined): Loadable<T> {
  if (message !== undefined) {
    return { kind: 'failed', message };
  }
  if (loadable?.kind !== 'loading') {
    return loadable ?? idle;
  }
  return loadable.previous === undefined ? idle : { kind: 'loaded', value: loadable.previous };
}

/** The island with one slot changed. */
function withSlot(
  island: TreeIsland,
  slot: Slot,
  change: {
    readonly loadable: (before: Loadable<never> | undefined) => Loadable<unknown>;
    readonly scan: (before: ScanState | undefined) => ScanState;
  },
): TreeIsland {
  switch (slot.kind) {
    case 'mongo-databases':
      return {
        ...island,
        mongodb: {
          ...island.mongodb,
          databases: change.loadable(island.mongodb.databases as Loadable<never>) as Loadable<readonly MongoDatabase[]>,
        },
      };
    case 'contents': {
      const before = island.mongodb.contents[slot.database] as Loadable<never> | undefined;
      const contents = {
        ...island.mongodb.contents,
        [slot.database]: change.loadable(before) as Loadable<DatabaseContents>,
      };
      return { ...island, mongodb: { ...island.mongodb, contents } };
    }
    case 'redis-databases':
      return {
        ...island,
        redis: {
          ...island.redis,
          databases: change.loadable(island.redis.databases as Loadable<never>) as Loadable<RedisDatabases>,
        },
      };
    case 'scan':
      return {
        ...island,
        redis: {
          ...island.redis,
          scans: { ...island.redis.scans, [slot.database]: change.scan(island.redis.scans[slot.database]) },
        },
      };
  }
}

/**
 * The island while the reads of a refresh are made: each one being read, with what it showed kept meanwhile; a scan
 * forgets the keys it had seen and starts again from the cursor `0`. A refresh of the whole connection forgets what
 * the collapsed databases held: it is read when each one is next expanded.
 */
export function whileRefreshing(island: TreeIsland, reads: readonly TreeRead[], now: number): TreeIsland {
  const slots = new Set(reads.map((each) => JSON.stringify(slotOf(each))));
  const isRead = (slot: Slot): boolean => slots.has(JSON.stringify(slot));
  const whole = isRead({ kind: 'mongo-databases' }) || isRead({ kind: 'redis-databases' });
  const kept: TreeIsland = whole
    ? {
        ...island,
        mongodb: {
          ...island.mongodb,
          contents: Object.fromEntries(
            Object.entries(island.mongodb.contents).filter(([database]) => isRead({ kind: 'contents', database })),
          ),
        },
        redis: {
          ...island.redis,
          scans: Object.fromEntries(
            Object.entries(island.redis.scans).filter(([database]) => isRead({ kind: 'scan', database })),
          ),
        },
      }
    : island;
  return reads.reduce(
    (changed, read) =>
      withSlot(changed, slotOf(read), {
        loadable: (before) => reading(before, now),
        scan: () => ({ scan: scanNamespaces.freshScan, scanning: { since: now } }),
      }),
    kept,
  );
}

/**
 * The island once the reads of a refresh answered: each result, or the message of its failure, under its node. A scan
 * that has not reached the end of its run stays scanning: its next call goes on from the cursor kept.
 */
export function refreshed(island: TreeIsland, results: readonly RefreshedRead[]): TreeIsland {
  return results.reduce((changed, { read, result }) => {
    const failed = result.kind === 'failed' ? result.message : undefined;
    return withSlot(changed, slotOf(read), {
      loadable: (before) => (result.kind === 'loaded' ? result : unread(before, failed ?? '')),
      scan: (before) => {
        if (result.kind !== 'loaded') {
          return { scan: before?.scan ?? scanNamespaces.freshScan, ...(failed === undefined ? {} : { failed }) };
        }
        const scan = scanNamespaces.afterPage(scanNamespaces.freshScan, result.value as scanNamespaces.ScanPage);
        const since = before?.scanning?.since ?? 0;
        return scan.ended === undefined ? { scan, scanning: { since } } : { scan };
      },
    });
  }, island);
}

/**
 * The island when a refresh ended without results (cancelled, or connecting first): each read fails with `message`
 * when there is one, or shows again what it showed before; a scan keeps what it saw and offers **Load more**.
 */
export function notRefreshed(island: TreeIsland, reads: readonly TreeRead[], message?: string): TreeIsland {
  return reads.reduce(
    (changed, read) =>
      withSlot(changed, slotOf(read), {
        loadable: (before) => unread(before, message),
        scan: (before) => {
          const scan = scanNamespaces.cancelled(before?.scan ?? scanNamespaces.freshScan);
          return message === undefined ? { scan } : { scan, failed: message };
        },
      }),
    island,
  );
}
