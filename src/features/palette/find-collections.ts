/**
 * Feature: palette.find-collections
 *
 * Reads the names of the databases, collections and views of a connected MongoDB connection, so that Go to finds them
 * without a delay. It is read in two rounds: the databases (`args` without `databases`), then the collections of each
 * database, one database at a time (`args.databases`). The names are kept until the connection is disconnected, and
 * read again when Go to opens more than 5 minutes after the last read.
 */
import type { CollectionName, KnownCollections } from './types';

/** How long the names are used before Go to reads them again, in ms (Datardo's choice). */
export const namesKeptMs = 5 * 60 * 1000;

/** What a round gives: the names of the databases, or the names of the collections, views and buckets. */
export type FoundCollections =
  | { readonly kind: 'databases'; readonly databases: readonly string[] }
  | { readonly kind: 'collections'; readonly names: readonly CollectionName[]; readonly more: boolean };

/** Whether the names known for a connection are to be read again when Go to opens at `now`. */
export function isStale(known: KnownCollections | undefined, now: number): boolean {
  return known === undefined || now - known.at > namesKeptMs;
}
