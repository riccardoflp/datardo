/**
 * Feature: document.keep-numeric-types
 *
 * A number typed as plain text (`5`, `6.5`, `5000000000`) keeps the type the value had in the database, unless the
 * user wrote another type explicitly (`NumberInt(5)`, `NumberLong(8)`, `NumberDecimal("1.10")`); the core decides it
 * (`core/features/src/document/keep_numeric_types.rs`). The window reads the text of an edit as the mongosh reader of
 * `query.parse` reads it (for now the one of the pipeline editor, `src/features/aggregate/mongosh`), noting which
 * numbers were written as digits alone, to say the reader's message before anything is sent.
 */
import type { Json } from '../../shared/engine-request';
import { type Makers } from '../aggregate/mongosh/helpers';
import { valueOf } from '../aggregate/mongosh/parse';
import { isRecord } from './types';

/** A value read from the user's text, with the numbers that were written as digits alone. */
export interface EditedValue {
  readonly value: Json;
  /** The numbers written as digits alone, by the identity of their value in `value`, with their digits. */
  readonly plain: ReadonlyMap<object, string>;
}

/** The value of a text the user typed, or the reader's message when it is not one. */
export type ReadEdit =
  { readonly ok: true; readonly edited: EditedValue } | { readonly ok: false; readonly message: string };

/** Reads the text of an edit as `query.parse` reads it, noting which numbers were written as digits alone. */
export function editedValueOf(source: string, makers: Makers): ReadEdit {
  const plain = new Map<object, string>();
  const read = valueOf(source, {
    ...makers,
    onPlainNumber: (value, digits) => {
      if (isRecord(value)) {
        plain.set(value, digits);
      }
    },
  });
  return read.ok ? { ok: true, edited: { value: read.value, plain } } : { ok: false, message: read.message };
}
