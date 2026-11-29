/**
 * Feature: index.hide
 *
 * What the window keeps of hiding an index from the query planner: the name of the index on `_id`, which the section
 * offers no action on. The core hides it, or lets queries use it again (`core/features/src/index/hide.rs`).
 */

/** The name of the `_id` index, which has no actions. */
export const idIndex = '_id_';
