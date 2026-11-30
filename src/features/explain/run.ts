/**
 * Feature: explain.run
 *
 * Asks the server for the explain of the query of the bar or of the pipeline, with the verbosity `executionStats`, so
 * that the server runs it to count what it examines. The read runs in the core (`core/features/src/explain/run.rs`);
 * the window keeps the texts of the query bar it is started with, their reading as a filter, a sort and a projection
 * ({@link readQuery}), and the shape of the result, whose {@link ExplainResult.failure} carries the message of a query
 * the time limit stopped.
 */
import type { Json } from '../../shared/engine-request';
import type { Makers } from '../aggregate/mongosh/helpers';
import { valueOf } from '../aggregate/mongosh/parse';
import { findOptions, type FindOptions } from '../query/find-options';
import { text } from './text';
import { isJsonDocument, type ExplainKind, type ExplainSummary, type IndexKey, type JsonDocument } from './types';

/** The texts of the query bar, as typed, with the collation and the hint of its options (`query.find-options`). */
export interface QueryTexts {
  readonly filter: string;
  readonly sort: string;
  readonly projection: string;
  readonly collation?: string;
  readonly hint?: string;
}

/** A field of the query bar that a refusal marks. */
export type QueryField = keyof QueryTexts;

/** The query read from the texts of the bar, or the field that is not valid and why. */
export type ReadQuery =
  | {
      readonly ok: true;
      readonly filter: JsonDocument;
      readonly sort?: JsonDocument;
      readonly projection?: JsonDocument;
      /** The collation and the hint, explained with the find. */
      readonly options: FindOptions;
    }
  | { readonly ok: false; readonly field: QueryField; readonly message: string };

/** What the Explain section shows of an explain: its kind, the output kept for **Raw**, the summary, the suggestion. */
export interface ExplainResult {
  readonly kind: ExplainKind;
  /** The output as the server returned it, with its types (`explain.raw`). */
  readonly output: Json;
  readonly summary: ExplainSummary;
  /** Given only when the explain has a COLLSCAN or an in-memory sort and the query has something an index serves. */
  readonly suggestion?: readonly IndexKey[];
  /** The server's message when the query explained failed, as when it took longer than the time limit. */
  readonly failure?: string;
}

type ReadText = { readonly ok: true; readonly value?: JsonDocument } | { readonly ok: false; readonly message: string };

function readText(typed: string | undefined, makers: Makers): ReadText {
  if (typed === undefined || typed.trim() === '') {
    return { ok: true };
  }
  const parsed = valueOf(typed, makers);
  if (!parsed.ok) {
    return { ok: false, message: parsed.message };
  }
  return isJsonDocument(parsed.value)
    ? { ok: true, value: parsed.value }
    : { ok: false, message: text.refusals.mustBeObject };
}

/**
 * The filter, the sort and the projection of the texts of the bar, then the collation and the hint; an empty filter
 * is `{}`. The first field that is not valid is the one marked.
 */
export function readQuery(texts: Partial<QueryTexts>, makers: Makers): ReadQuery {
  const fields: readonly QueryField[] = ['filter', 'sort', 'projection'];
  const read: Partial<Record<QueryField, JsonDocument>> = {};
  for (const field of fields) {
    const result = readText(texts[field], makers);
    if (!result.ok) {
      return { ok: false, field, message: result.message };
    }
    if (result.value !== undefined) {
      read[field] = result.value;
    }
  }
  const options = findOptions(texts.collation ?? '', texts.hint ?? '');
  if (!options.ok) {
    const [fault] = options.faults;
    if (fault !== undefined) {
      return { ok: false, field: fault.field, message: fault.message };
    }
  }
  const { filter = {}, sort, projection } = read;
  return {
    ok: true,
    filter,
    ...(sort === undefined ? {} : { sort }),
    ...(projection === undefined ? {} : { projection }),
    options: options.ok ? options.options : {},
  };
}
