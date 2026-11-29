/**
 * What the tests of the saved-query area start the features from: `shop.orders` on Local, whose queries folder is
 * `C:\repo\.mongoster\queries`, on Production, and on Bare, which has no queries folder; the queries of the
 * collection as `saved-query.list` reads them.
 */
import { connectionId } from '../../../src/shared/ids';
import type { AppState } from '../../../src/shared/state';
import type { CollectionQueries } from '../../../src/features/saved-query/list';
import {
  type FindText,
  type FolderSavedQuery,
  type MySavedQuery,
  type PipelineText,
  type QueryText,
  type RecentQuery,
  type SavedQuery,
} from '../../../src/features/saved-query/types';
import { mongoConnection, stateWith } from '../connection/context';

/** The queries folder of Local. */
export const repoFolder = 'C:\\repo\\.mongoster\\queries';

/** Local, with its queries folder. */
export const local = mongoConnection({ queriesFolder: repoFolder });

/** Production, with the same queries folder. */
export const production = mongoConnection({
  id: connectionId('c-prod'),
  name: 'Production',
  queriesFolder: repoFolder,
});

/** Bare, with no queries folder. */
export const bare = mongoConnection({ id: connectionId('c-bare'), name: 'Bare' });

/** 18 November 2026, 09:00 UTC. */
export const now = Date.UTC(2026, 10, 18, 9);

/** The app's state with the three connections. */
export function appState(): AppState {
  return stateWith([local, production, bare]);
}

/** A find. */
export function find(filter: string, sort = '', projection = ''): FindText {
  return { kind: 'find', filter, sort, projection };
}

/** A pipeline of stages `[name, body]` or `[name, body, enabled]`. */
export function pipeline(...stages: readonly (readonly [string, string, boolean?])[]): PipelineText {
  return {
    kind: 'pipeline',
    stages: stages.map(([name, body, enabled]) => ({ name, body, enabled: enabled ?? true })),
  };
}

/** A saved query for me of `shop.orders`. */
export function mine(
  name: string,
  query: QueryText = find('{ status: "paid" }'),
  more: Partial<MySavedQuery> = {},
): MySavedQuery {
  return { place: 'me', name, database: 'shop', collection: 'orders', query, at: now - 60_000, ...more };
}

/** A saved query in the folder of `shop.orders`, in the file `shop/orders/<file>`. */
export function inFolder(
  name: string,
  file: string,
  query: QueryText = find('{ status: "paid" }'),
  more: Partial<FolderSavedQuery> = {},
): FolderSavedQuery {
  return { place: 'folder', name, database: 'shop', collection: 'orders', query, file: `shop/orders/${file}`, ...more };
}

/** The queries of `shop.orders` on Local, as `saved-query.list` reads them. */
export function listOf(
  saved: readonly SavedQuery[] = [],
  recent: readonly RecentQuery[] = [],
  more: Partial<CollectionQueries> = {},
): CollectionQueries {
  return {
    connectionName: 'Local',
    database: 'shop',
    collection: 'orders',
    queriesFolder: repoFolder,
    saved,
    recent,
    files: saved.flatMap((each) => (each.place === 'folder' ? [each.file] : [])),
    skipped: [],
    ...more,
  };
}
