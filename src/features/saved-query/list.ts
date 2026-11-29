/**
 * Feature: saved-query.list
 *
 * The saved and the recent queries of one collection of one connection, as the core lists them for the queries list
 * (`core/features/src/saved_query/list.rs`).
 */
import { type SkippedFile } from './read-folder';
import { type RecentQuery, type SavedQuery } from './types';

/** The saved and recent queries of a collection, as the queries list shows them. */
export interface CollectionQueries {
  readonly connectionName: string;
  readonly database: string;
  readonly collection: string;
  /** The connection's queries folder, when it has one. */
  readonly queriesFolder?: string;
  /** In order of name, then the files for this connection, the other files, the one for me. */
  readonly saved: readonly SavedQuery[];
  /** Newest first, at most 50. */
  readonly recent: readonly RecentQuery[];
  /** Every file of the queries folder: the paths a new file must not take (`saved-query.file-path`). */
  readonly files: readonly string[];
  /** The files of the folder that could not be read. */
  readonly skipped: readonly SkippedFile[];
}
