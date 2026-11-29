/**
 * Feature: search.scan
 *
 * Reads each collection of the search from its first document and keeps the documents in which the text is found,
 * three collections at a time, with **Stop**. The read runs in the core (`core/features/src/search/scan.rs`); the window
 * keeps how many results it lists per collection ({@link shownPerCollection}).
 */

/** The results of a collection that are listed; the others are counted. */
export const shownPerCollection = 50;
