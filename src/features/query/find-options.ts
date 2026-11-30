/**
 * Ported from Mongoster 0.11.0's `src/queries.ts › toCollation`, `toHint`, `findOptions`
 * Feature: query.find-options
 *
 * The collation and the hint of a find, from the texts of **Collation** and **Hint**: the collation a document with a
 * `locale`, the hint the name of an index (`status_1`, also written `"status_1"`) or its keys (`{ status: 1 }`). An
 * empty text is none. The core's `core/features/src/query/find_options.rs` decides the same for what it sends; the
 * window reads them here to outline a field and open the row before anything is sent.
 */
import type { Json } from '../../shared/engine-request';
import { isSubdocument, type JsonObject } from './mongosh/ejson';
import { idOfTime, parsedValue } from './parse';
import { text } from './text';
import type { QueryField } from './types';

/** The index a find must use: its name, or its keys (canonical Extended JSON). */
export type Hint = string | JsonObject;

/** The collation and the hint of a find; each absent when its text is empty. */
export interface FindOptions {
  readonly collation?: JsonObject;
  readonly hint?: Hint;
}

/** Why a text of the row is refused: not mongosh or not an object, a collation without a locale, a hint in quotes that is no name. */
export type FaultKind = 'syntax' | 'collation' | 'hint';

/** A field of the row at fault, and its message. */
export interface OptionFault {
  readonly field: Extract<QueryField, 'collation' | 'hint'>;
  readonly kind: FaultKind;
  readonly message: string;
}

/** The options, or the fields at fault, **Collation** before **Hint**. */
export type FindOptionsResult =
  | { readonly ok: true; readonly options: FindOptions }
  | { readonly ok: false; readonly faults: readonly OptionFault[] };

/** The value of a text in mongosh syntax; the time and the ids it could make are of no use to a collation or a hint. */
function valueOf(written: string): Json | undefined {
  const parsed = parsedValue(written, 0, () => idOfTime(0));
  return parsed.ok ? parsed.value : undefined;
}

function syntax(field: OptionFault['field']): OptionFault {
  return { field, kind: 'syntax', message: text.run.syntax };
}

type Read<T> =
  { readonly ok: true; readonly value: T | undefined } | { readonly ok: false; readonly fault: OptionFault };

function collationOf(written: string): Read<JsonObject> {
  if (written.trim() === '') {
    return { ok: true, value: undefined };
  }
  const value = valueOf(written);
  if (!isSubdocument(value)) {
    return { ok: false, fault: syntax('collation') };
  }
  if (typeof value['locale'] !== 'string') {
    return { ok: false, fault: { field: 'collation', kind: 'collation', message: text.findOptions.needsLocale } };
  }
  return { ok: true, value };
}

function hintOf(written: string): Read<Hint> {
  const trimmed = written.trim();
  if (trimmed === '') {
    return { ok: true, value: undefined };
  }
  if (trimmed.startsWith('{')) {
    const keys = valueOf(trimmed);
    return isSubdocument(keys) ? { ok: true, value: keys } : { ok: false, fault: syntax('hint') };
  }
  if (!/^["'`]/.test(trimmed)) {
    return { ok: true, value: trimmed };
  }
  const name = valueOf(trimmed);
  if (name === undefined) {
    return { ok: false, fault: syntax('hint') };
  }
  return typeof name === 'string' && name !== ''
    ? { ok: true, value: name }
    : { ok: false, fault: { field: 'hint', kind: 'hint', message: text.findOptions.hint } };
}

/**
 * Feature: query.find-options
 *
 * The collation and the hint of the texts of **Collation** and **Hint**, each left out when its text is empty; or the
 * fields at fault, **Collation** before **Hint**, each with its message.
 */
export function findOptions(collation: string, hint: string): FindOptionsResult {
  const readCollation = collationOf(collation);
  const readHint = hintOf(hint);
  if (readCollation.ok && readHint.ok) {
    return {
      ok: true,
      options: {
        ...(readCollation.value === undefined ? {} : { collation: readCollation.value }),
        ...(readHint.value === undefined ? {} : { hint: readHint.value }),
      },
    };
  }
  const faults = [readCollation, readHint].flatMap((read) => (read.ok ? [] : [read.fault]));
  return { ok: false, faults };
}

/** Whether the row of **Collation** and **Hint** is shown: **Options** opened it, or one of the two has a text. */
export function isOptionsRowShown(state: {
  readonly optionsOpen: boolean;
  readonly texts: { readonly collation: string; readonly hint: string };
}): boolean {
  return state.optionsOpen || state.texts.collation.trim() !== '' || state.texts.hint.trim() !== '';
}
