/**
 * Feature: index.list
 *
 * What the window keeps of the list of the indexes of a collection: whether a build is in progress, for the section to
 * read the list again every second. The core reads the list (`core/features/src/index/list.rs`).
 */
import { type IndexList } from './types';

/** Whether a list shows a build in progress: the section reads it again every second, with `currentOp`. */
export function isBuilding(list: IndexList): boolean {
  return list.indexes.some((index) => index.building);
}
