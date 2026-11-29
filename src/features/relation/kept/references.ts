/**
 * The references kept per connection and database (`relation.read`, "The references kept"): found once in the
 * background, kept until Datardo quits, made old by **Refresh**, replaced by a diagram, forgotten on a disconnect. The
 * core keeps and changes them (`core/features/src/relation/kept/references.rs`); the window reads the entry of a
 * database ({@link keptFor}).
 */
import type { ConnectionId } from '../../../shared/ids';
import type { ReferenceGraph } from '../types';

/** What is kept for one database. */
export interface KeptEntry {
  readonly connection: ConnectionId;
  readonly database: string;
  /** The references last found; absent until a read ends. */
  readonly graph?: ReferenceGraph;
  /** Whether **Refresh** made them old since. */
  readonly old: boolean;
  /** Whether a read for the tabs is under way: tabs that ask meanwhile wait for it. */
  readonly reading: boolean;
}

/** Everything kept, one entry per connection and database. */
export type KeptReferences = readonly KeptEntry[];

function isOf(entry: KeptEntry, connection: ConnectionId, database?: string): boolean {
  return entry.connection === connection && (database === undefined || entry.database === database);
}

/** What is kept for a database, when anything is. */
export function keptFor(kept: KeptReferences, connection: ConnectionId, database: string): KeptEntry | undefined {
  return kept.find((entry) => isOf(entry, connection, database));
}
