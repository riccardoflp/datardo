/**
 * Feature: compare.read-details
 *
 * Reads again, by `_id`, the documents of the differences the list shows, to say what differs in each, and the
 * selected document for the inspector island. The read runs in the core (`core/features/src/compare/read_details.rs`);
 * the window keeps the shape of what it gives.
 */
import type { Json } from '../../shared/engine-request';
import type { FieldRow } from './field-diff';

/** An entry of the list: the fields of a different document, or the text of a document on one side only. */
export type DetailEntry =
  | {
      readonly kind: 'different';
      readonly id: Json;
      readonly rows: readonly FieldRow[];
      readonly summary: string;
    }
  | { readonly kind: 'only-left' | 'only-right'; readonly id: Json; readonly preview: string };

/** The document of a selected row, or the sentence that says it is gone. */
export type SelectedDocument =
  { readonly kind: 'document'; readonly document: Json } | { readonly kind: 'gone'; readonly message: string };
