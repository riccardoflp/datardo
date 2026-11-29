/**
 * Feature: key.switch-database
 *
 * Shows the keys of another database of the same server: the keys tab of that database, opened or made active. It
 * reads nothing of its own: the databases and their numbers of keys are those the tree last read (`INFO keyspace`,
 * `CONFIG GET databases`), given in `args.databases`. The tab of the other database has a client of its own, which
 * sends `SELECT <n>` once; no command is sent on the tabs that are open.
 */
import { text } from './text';
import { databaseName, fieldsOf } from './types';

/** How many databases a server has when the tree has not said (Redis's default). */
export const defaultDatabases = 16;

/** A database of the list, as Go to shows it: `db0 · 1,204 keys`, `db3 · empty`. */
export interface DatabaseChoice {
  readonly database: number;
  readonly label: string;
  readonly present: boolean;
}

/** The databases of the server, from `args.databases`: `{ count, keys: { "0": 1204, "3": 5 } }`. */
export function databaseList(args: Readonly<Record<string, unknown>>, present: number): readonly DatabaseChoice[] {
  const databases = fieldsOf(args['databases']);
  const count =
    typeof databases['count'] === 'number' && databases['count'] > 0 ? databases['count'] : defaultDatabases;
  const keys = fieldsOf(databases['keys']);
  return Array.from({ length: count }, (_, database) => {
    const number = keys[String(database)];
    return {
      database,
      label: text.switchDatabase.choice(databaseName(database), typeof number === 'number' ? number : 0),
      present: database === present,
    };
  });
}
