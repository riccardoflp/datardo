/**
 * Feature: advisor.read-indexes
 *
 * The collections of a scope, each with its indexes, their sizes, how often each was used and since when, read in three
 * steps (`databases`, `collections`, then `indexes` for at most eight collections at a time). The read runs in the core
 * (`core/features/src/advisor/read_indexes.rs`); the window keeps the shape of its result and the batches of
 * collections it reads the indexes of ({@link collectionBatches}), with {@link scopeIndexes} to put their replies
 * together. Ported from Mongoster's `src/advisor.ts` (`databases`, `collections`).
 */
import type { AdvisorCollection, FailedCollection } from './types';

/** How many collections are read at a time. */
export const collectionsAtATime = 8;

/** A collection to read, by its database and its name. */
export interface CollectionName {
  readonly database: string;
  readonly collection: string;
}

/** What one call gave, by its step. */
export type IndexesReply =
  | { readonly step: 'databases'; readonly databases: readonly string[] }
  | {
      readonly step: 'collections';
      readonly collections: readonly CollectionName[];
      readonly profiled: readonly string[];
      /** The server's message when the collections of a database could not be listed. */
      readonly error?: string;
    }
  | {
      readonly step: 'indexes';
      readonly collections: readonly AdvisorCollection[];
      readonly failed: readonly FailedCollection[];
    };

/** What the read returns once every call has answered. */
export interface ScopeIndexes {
  readonly databases: readonly string[];
  /** The databases that have a `system.profile` collection. */
  readonly profiled: readonly string[];
  /** The collections that have at least one index. */
  readonly collections: readonly AdvisorCollection[];
  readonly failed: readonly FailedCollection[];
}

/** The collections in batches of eight, as the calls of the step `indexes` read them. */
export function collectionBatches(collections: readonly CollectionName[]): readonly (readonly CollectionName[])[] {
  const batches: CollectionName[][] = [];
  for (let start = 0; start < collections.length; start += collectionsAtATime) {
    batches.push(collections.slice(start, start + collectionsAtATime));
  }
  return batches;
}

/** The result of the read, from the databases, the reply of the step `collections` and those of the step `indexes`. */
export function scopeIndexes(
  databases: readonly string[],
  listed: Extract<IndexesReply, { step: 'collections' }>,
  indexes: readonly Extract<IndexesReply, { step: 'indexes' }>[],
): ScopeIndexes {
  return {
    databases,
    profiled: listed.profiled,
    collections: indexes.flatMap((each) => each.collections),
    failed: indexes.flatMap((each) => each.failed),
  };
}
