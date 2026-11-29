/**
 * Feature: saved-query.connection-list
 *
 * Every saved query the current connection can run, whatever its collection, for Go to and for **Pinned** of the tree
 * island, as the core lists them (`core/features/src/saved_query/connection_list.rs`), and the arguments that run one
 * of them or a pin.
 */
import type { Json } from '../../shared/engine-request';
import type { Pin } from '../../shared/state/nav';
import { queryJson, type SavedQuery } from './types';

/** A saved query as Go to lists it. */
export interface ConnectionQueryItem {
  readonly query: SavedQuery;
  /** Its name. */
  readonly title: string;
  /** `shop.orders · Me` or `shop.orders · Folder`. */
  readonly context: string;
  /** The query on one line, as in the queries list. */
  readonly line: string;
}

/** The saved queries of a connection. */
export interface ConnectionQueries {
  readonly connectionName: string;
  readonly items: readonly ConnectionQueryItem[];
}

/**
 * What a click on a pinned saved query starts `saved-query.run` with: the query it names, read from the list, so that
 * a query saved again runs as it is now; for one for me, the query the pin holds when it is no longer listed.
 */
export function pinRunArgs(connection: string, pin: Extract<Pin, { kind: 'saved-query' }>): Json {
  const place = pin.place ?? 'me';
  return {
    connection,
    database: pin.database,
    collection: pin.collection,
    saved: { place, name: pin.name, ...(pin.file === undefined ? {} : { file: pin.file }) },
    ...(pin.query === undefined ? {} : { query: pin.query }),
  };
}

/** What choosing an item, or its pin, starts `saved-query.run` with. */
export function runArgs(connection: string, query: SavedQuery): Json {
  return {
    connection,
    database: query.database,
    collection: query.collection,
    query: queryJson(query.query),
    name: query.name,
  };
}
