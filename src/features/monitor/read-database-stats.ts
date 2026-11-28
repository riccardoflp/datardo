/**
 * Feature: monitor.read-database-stats
 *
 * The collections, views, documents and sizes of every database. Its reads, `listDatabases` and the `dbStats` of each
 * database 8 at a time, are the core's (`core/features/src/monitor/read_database_stats.rs`), which carries them as a
 * continuing read (D84); here are what they give: the names of the databases, for the **Database** lists of the page
 * (the step `list`), and the statistics of every database, which the Stats section shows (the step `stats`).
 */
import type { Failure, PartRead } from './parts/failure';

/** The numbers of one database. */
export interface DatabaseNumbers {
  readonly collections: number;
  readonly views: number;
  /** The documents. */
  readonly objects: number;
  readonly dataSize: number;
  readonly storageSize: number;
  readonly indexes: number;
  readonly indexSize: number;
}

/** One database: its numbers, or the failure of its `dbStats`. */
export interface DatabaseStats {
  readonly name: string;
  readonly numbers?: DatabaseNumbers;
  readonly failure?: Failure;
}

/** What the step `list` gives: the names of the databases, or the failure of `listDatabases`. */
export interface DatabaseStatsRead {
  readonly step: 'list';
  readonly databases: PartRead<readonly string[]>;
}
