/**
 * Feature: document.insert
 *
 * What the window keeps of inserting the documents of the insert dialog: what the undo history keeps of an insert,
 * the `_id`s the documents carry. The core runs the insert (`core/features/src/document/insert.rs`).
 */
import { keptCollection, type DocumentPlace, type JsonRecord, type KeptDocuments } from './types';

/** What the undo history keeps of an insert: the `_id`s the documents carry, the others coming from the replies. */
export function insertedKept(place: DocumentPlace, documents: readonly JsonRecord[]): KeptDocuments {
  const ids = documents.flatMap((document) => (document['_id'] === undefined ? [] : [document['_id']]));
  return { kind: 'inserted', ...keptCollection(place), ids, count: documents.length };
}
