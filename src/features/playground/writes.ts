/**
 * Feature: playground.writes
 *
 * What holds for every write a script makes: refused on a read-only connection, confirmed first when it drops a
 * collection or a database and never otherwise (D40), not recorded in the undo history, and published for redis-oplog
 * when it is a write to documents. The core checks each call the process of the run sends, before anything is sent
 * (`core/features/src/playground/writes.rs`): no code of the script can go around it.
 *
 * The writes to publish are given to `oplog.playground-writes` as {@link PlaygroundWrite}, which is that card's input:
 * the call as the script made it, with its session and whether a transaction was open.
 */
import type { Json } from '../../shared/engine-request';

/**
 * A write to documents made with a method of a collection, to publish for redis-oplog: the input of
 * `oplog.playground-writes`. Those of a transaction wait for its commit (`playground.sessions`).
 */
export interface PlaygroundWrite {
  readonly database: string;
  readonly collection: string;
  /** The method as the script called it: `insertOne`, `updateMany`, `bulkWrite`… */
  readonly method: string;
  /** Its arguments as canonical Extended JSON, the options with them. */
  readonly arguments: readonly Json[];
  /** The number of the run's session it was made in, when it was. */
  readonly session?: number;
  /**
   * What the core learned running it, as `oplog.playground-writes` takes it (its `PlaygroundWrite`): kept
   * with the write while its transaction waits for the commit.
   */
  readonly learned?: Json;
}
