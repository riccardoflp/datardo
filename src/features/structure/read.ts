/**
 * Feature: structure.read
 *
 * Reads what a database is made of, without reading any document: its collections and views with their options,
 * their indexes, their search indexes and their shard keys, reduced to what `structure.steps` compares. The read runs in
 * the core (`core/features/src/structure/read.rs`); the window keeps the shape of what it gives for each side.
 */
import type { DatabaseStructure } from './types';

/** What the read gives: the structure, or the server's message of the read that failed it. */
export type StructureRead =
  | { readonly kind: 'structure'; readonly structure: DatabaseStructure }
  | { readonly kind: 'error'; readonly message: string };

/** What the page is given: the structure of each side, or the message of the read that failed it. */
export interface BothStructures {
  readonly left: StructureRead;
  readonly right: StructureRead;
}
