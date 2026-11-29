/**
 * Feature: aggregate.autocomplete
 *
 * What is suggested while typing the body of a stage, or the pipeline as text: stages, operators, fields and values
 * that fit where the cursor is. The list, its keys and what each place suggests are those of the query bar
 * (`query.autocomplete`, `query.suggestions`), read with the kind of the stage or of the whole pipeline. The fields are
 * those of a sample of 500 documents of the collection (`query.field-hints`) for the first stage; for a later stage,
 * those of the documents in the table when it shows the output of the stage just before it and that output is not
 * empty. Nothing is evaluated (D10): the text is only scanned up to the cursor.
 */
import type { Json } from '../../shared/engine-request';
import { hintsOfDocuments, type FieldHint } from '../query/field-hints';
import { upToIndex, type PipelineEditor } from './types';

export type { FieldHint } from '../query/field-hints';
export type { SearchIndexHint, Suggestion, Suggestions } from '../query/suggestions';
export { sampleSize, hintsTimeLimitMs as sampleTimeLimitMs } from '../query/field-hints';

/** The fields of documents, with their types and shares: those of a sample, or of the output in the table. */
export function fieldsOfDocuments(documents: readonly Json[]): readonly FieldHint[] {
  return hintsOfDocuments(documents);
}

/** What the table shows: the output of the pipeline up to the stage `upTo`, or nothing yet. */
export interface TableOutput {
  readonly upTo: number;
  readonly documents: readonly Json[];
}

/**
 * The fields suggested in the stage `index`: those of the documents in the table when it shows the output of the stage
 * just before and that output is not empty, otherwise those of the collection. In the text (`index` undefined), those
 * of the collection.
 */
export function fieldsForStage(
  index: number | undefined,
  table: TableOutput | undefined,
  collectionFields: readonly FieldHint[],
): readonly FieldHint[] {
  if (index === undefined || index === 0 || table === undefined || table.documents.length === 0) {
    return collectionFields;
  }
  return table.upTo === index - 1 ? fieldsOfDocuments(table.documents) : collectionFields;
}

/** What the table shows of the pipeline of `editor` with `documents`. */
export function tableOutput(editor: PipelineEditor, documents: readonly Json[]): TableOutput {
  return { upTo: upToIndex(editor), documents };
}
