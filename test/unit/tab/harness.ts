/**
 * What the tests of the tab area start from: the saved connections Local (MongoDB), Cache local (Redis) and Staging,
 * what a tab shows, and the context a feature is planned in.
 */
import type { ConnectionView } from '../../../src/shared/connection';
import { noSecretsSaved } from '../../../src/shared/connection';
import type { Context } from '../../../src/shared/feature';
import { connectionId, featureId, type ConnectionId } from '../../../src/shared/ids';
import type { AppState } from '../../../src/shared/state';
import type { TabShows } from '../../../src/shared/state/tabs';

/** A saved connection. */
export function saved(
  id: string,
  name: string,
  engine: 'mongodb' | 'redis',
  more: Partial<ConnectionView> = {},
): ConnectionView {
  return {
    id: connectionId(id),
    name,
    engine,
    hosts: engine === 'mongodb' ? 'localhost:27017' : 'localhost:6379',
    readOnly: false,
    keepsUndo: true,
    secrets: noSecretsSaved,
    ...more,
  };
}

export const local = saved('local', 'Local', 'mongodb', { color: 'blue' });
export const cacheLocal = saved('cache-local', 'Cache local', 'redis', { color: 'green' });
export const staging = saved('staging', 'Staging', 'mongodb');

/** A page of the app. */
export function appPage(page: string): TabShows {
  return { kind: 'app', page };
}

/** A collection on a connection. */
export function collection(name: string, database = 'shop', connection: ConnectionId = local.id): TabShows {
  return { kind: 'collection', connection, database, collection: name };
}

/** The keys of a Redis database. */
export function keys(database = 0, connection: ConnectionId = cacheLocal.id): TabShows {
  return { kind: 'keys', connection, database, separator: ':' };
}

/** A document of `shop.orders` on Local. */
export function document(id: string, idJson?: string): TabShows {
  return {
    kind: 'document',
    connection: local.id,
    database: 'shop',
    collection: 'orders',
    id,
    ...(idJson === undefined ? {} : { idJson }),
  };
}

export const home = appPage('home');
export const orders = collection('orders');
export const users = collection('users');

/** A context on a state, for a feature. */
export function contextOf(state: AppState, feature: string): Context {
  return {
    feature: featureId(feature),
    now: 0,
    platform: 'windows',
    startedBy: 'user',
    target: { kind: 'app' },
    state,
  };
}
