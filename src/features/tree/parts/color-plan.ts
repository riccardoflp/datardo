/**
 * What `tree.set-collection-color` and `tree.set-database-color` share: what they were started on (the node of the
 * tree, or from Go to the active tab), and the plan of one app step that writes the entry of the map on the connection
 * (`tree.color-of`).
 */
import { type TabShows } from '../../../shared/state/tabs';
import { type ColorTarget } from '../color-of';

/** The collection, view or bucket a tab was opened on: a collection tab, a document tab, the page of a bucket. */
export function collectionOfShows(shows: TabShows): ColorTarget | undefined {
  switch (shows.kind) {
    case 'collection':
    case 'document':
      return { kind: 'collection', database: shows.database, collection: shows.collection };
    case 'page': {
      const bucket = shows.page === 'gridfs' ? shows.of?.[0] : undefined;
      return bucket === undefined || shows.database === undefined
        ? undefined
        : { kind: 'bucket', database: shows.database, bucket };
    }
    case 'app':
    case 'keys':
    case 'key':
    case 'playground':
    case 'console':
      return undefined;
  }
}

/** The database a tab was opened on: that of a collection tab, a GridFS page, a keys or key tab, a page of one. */
export function databaseOfShows(shows: TabShows): ColorTarget | undefined {
  switch (shows.kind) {
    case 'collection':
    case 'document':
      return { kind: 'database', database: shows.database };
    case 'keys':
    case 'key':
      return { kind: 'database', database: shows.database };
    case 'page':
      return shows.database === undefined ? undefined : { kind: 'database', database: shows.database };
    case 'app':
    case 'playground':
    case 'console':
      return undefined;
  }
}
