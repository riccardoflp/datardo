/**
 * Feature: tree.exclude-from-searches
 *
 * Leaves a database, a collection, a view or a GridFS bucket, or a whole connection, out of searches, or puts it
 * back. Started from the menu of the tree with `{ connection, action, nodes: [{ database, collection?, view?,
 * bucket? }] }`, from the menu of a connection with `{ connection, action, scope: 'connection' }`, and from Go to on
 * the collection, view or bucket of the active tab, which it excludes, or includes when it is excluded.
 */
import type { ConnectionView } from '../../shared/connection';
import { type Context } from '../../shared/feature';
import { savedConnection } from '../../shared/state/connections';
import { activeTabOf, tabConnectionOf } from '../../shared/state/tabs';
import { collectionOfShows } from './parts/color-plan';
import { type ExclusionNode } from './parts/exclusion-plan';

/** The collection, view or bucket of the active tab, and its connection: what Go to acts on. */
export function activeTabNode(
  context: Pick<Context, 'state'>,
): { readonly connection: ConnectionView; readonly node: ExclusionNode } | undefined {
  const active = activeTabOf(context.state.tabs);
  const target = active === undefined ? undefined : collectionOfShows(active.shows);
  const id = active === undefined ? undefined : tabConnectionOf(active);
  const connection = id === undefined ? undefined : savedConnection(context.state.connections, id);
  if (connection?.engine !== 'mongodb' || target === undefined || typeof target.database !== 'string') {
    return undefined;
  }
  switch (target.kind) {
    case 'collection':
      return { connection, node: { database: target.database, collection: target.collection } };
    case 'bucket':
      return { connection, node: { database: target.database, bucket: target.bucket } };
    case 'database':
      return undefined;
  }
}
