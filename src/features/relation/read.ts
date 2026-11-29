/**
 * Feature: relation.read
 *
 * Samples every collection of a database, looks up the values that could be references, and gives the references of
 * the database. The read runs in the core (`core/features/src/relation/read.rs`); the window keeps the sizes of sample
 * the diagram offers.
 */

/** The sizes of **Sample** in the diagram. */
export const diagramSamples = [100, 500, 2000] as const;
