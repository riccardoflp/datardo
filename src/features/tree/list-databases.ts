/**
 * Feature: tree.list-databases
 *
 * Reads the databases of a MongoDB connection with their sizes on disk, sorted by name. A user who may not list the
 * databases gets the database named in the connection string, or `test`, with no size, and no error.
 */
import type { Json } from '../../shared/engine-request';
import { type ConnectionId } from '../../shared/ids';
import type { AppState } from '../../shared/state';
import { savedConnection } from '../../shared/state/connections';

/** The database a connection string names, as the driver reads it: `app` in `mongodb://ada@db1:27017/app?tls=true`. */
export function databaseOfAddress(address: string): string | undefined {
  const rest = address.replace(/^mongodb(\+srv)?:\/\//u, '');
  const slash = rest.indexOf('/');
  if (slash < 0) {
    return undefined;
  }
  const path = rest.slice(slash + 1).split('?')[0] ?? '';
  try {
    const name = decodeURIComponent(path);
    return name === '' ? undefined : name;
  } catch {
    // A path that is not valid percent-encoding is the name as written: the driver would refuse it before this.
    return path;
  }
}

/** The arguments of this read for a saved connection: `{ connection, fallback }`, the database to show when listing is refused. */
export function listDatabasesArgs(state: AppState, connection: ConnectionId): Json {
  const address = savedConnection(state.connections, connection)?.address ?? '';
  return { connection, fallback: databaseOfAddress(address) ?? 'test' };
}
