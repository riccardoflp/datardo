/**
 * Feature: monitor.read-collection-stats
 *
 * The documents and sizes of each collection of one database. Its reads, `listCollections` and the `$collStats` of
 * each collection that is not a view 8 at a time, are the core's (`core/features/src/monitor/read_collection_stats.rs`),
 * which carries them as a continuing read (D84) and gives the statistics of every collection, the largest first,
 * without the `system.` collections; here is what it gives.
 */
import type { Failure } from './parts/failure';

/** The kinds of the entries of a database. */
export type CollectionType = 'collection' | 'timeseries' | 'view';

/** An entry of a database, as `listCollections` gives it. */
export interface CollectionEntry {
  readonly name: string;
  readonly type: CollectionType;
}

/** The numbers of a collection, from `storageStats`. */
export interface CollectionNumbers {
  readonly count: number;
  readonly size: number;
  readonly avgObjSize: number;
  readonly storageSize: number;
  readonly nindexes: number;
  readonly totalIndexSize: number;
  readonly capped: boolean;
}

/** One collection: its numbers, the failure of its `$collStats`, or neither for a view. */
export interface CollectionStats extends CollectionEntry {
  readonly numbers?: CollectionNumbers;
  readonly failure?: Failure;
}
