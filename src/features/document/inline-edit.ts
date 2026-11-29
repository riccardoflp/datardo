/**
 * Feature: document.inline-edit
 *
 * What the window keeps of changing one value of a document from its cell or from the inspector's tree: whether a
 * field path is `_id` or inside it, which cannot be changed. The core runs the edit
 * (`core/features/src/document/inline_edit.rs`).
 */

/** Whether a field path is `_id` or inside it, which cannot be changed. */
export function isIdPath(path: string): boolean {
  return path === '_id' || path.startsWith('_id.');
}
