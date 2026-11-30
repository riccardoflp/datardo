/**
 * Feature: query.run
 *
 * Sends the filter, the sort and the projection of the bar, with the collation and the hint of its options
 * (`query.find-options`), to the server with `find` and gives one page of the result, every value with its BSON type
 * (canonical Extended JSON, D32). The core sends it (`core/features/src/query/run.rs`); the window checks it here
 * first, to outline the fields at fault.
 */
import type { Document } from '../table/types';
import { isSubdocument, type JsonObject } from './mongosh/ejson';
import { findOptions, type FindOptions } from './find-options';
import { idOfTime, parsedValue } from './parse';
import { text } from './text';
import { type ErrorLine, type QueryField, type QueryTexts } from './types';

/** A query read from the bar: the values to send. */
export interface CheckedQuery {
  readonly filter: JsonObject;
  readonly sort?: JsonObject;
  readonly projection?: JsonObject;
  readonly skip: number;
  readonly limit?: number;
  /** The collation and the hint. */
  readonly options: FindOptions;
}

/** The query of the bar, or why it is refused and which fields are outlined. */
export type QueryCheck =
  | { readonly ok: true; readonly query: CheckedQuery }
  | { readonly ok: false; readonly code: string; readonly message: string; readonly invalid: readonly QueryField[] };

/** What a page of the result gives: its documents, or the failure of the server, for the error line. */
export interface RunResult {
  readonly documents: readonly Document[];
  /** The server's message when the `find` failed: the error line shows it, and the table keeps what it showed. */
  readonly failure?: string;
}

function objectOf(written: string, now: number): JsonObject | undefined | 'invalid' {
  if (written.trim() === '') {
    return undefined;
  }
  const parsed = parsedValue(written, now, () => idOfTime(now));
  return parsed.ok && isSubdocument(parsed.value) ? parsed.value : 'invalid';
}

function wholeNumber(written: string): number | undefined {
  const trimmed = written.trim();
  return /^\d+$/.test(trimmed) && Number.isSafeInteger(Number(trimmed)) ? Number(trimmed) : undefined;
}

/**
 * The query of the bar's texts as `query.run` sends it, or its refusal: a field that is not mongosh syntax or not an
 * object (`/syntax`), a **Skip** that is not a whole number, 0 or more (`/skip`), a **Limit** that is not a whole
 * number, 1 or more (`/limit`), a collation without a locale (`/collation`), a hint in quotes that is not a name
 * (`/hint`). Every field at fault is outlined; the message is the first refusal's.
 */
export function checkedQuery(texts: QueryTexts, now: number): QueryCheck {
  const options = findOptions(texts.collation, texts.hint);
  const faults = options.ok ? [] : options.faults;
  const faultOf = (kind: 'syntax' | 'collation' | 'hint') => faults.find((fault) => fault.kind === kind);
  const filter = objectOf(texts.filter, now);
  const sort = objectOf(texts.sort, now);
  const projection = objectOf(texts.project, now);
  const skip = texts.skip.trim() === '' ? 0 : wholeNumber(texts.skip);
  const limit = texts.limit.trim() === '' ? undefined : wholeNumber(texts.limit);
  const limitBad = texts.limit.trim() !== '' && (limit === undefined || limit < 1);
  const syntax: QueryField[] = [
    ...(filter === 'invalid' ? (['filter'] as const) : []),
    ...(sort === 'invalid' ? (['sort'] as const) : []),
    ...(projection === 'invalid' ? (['project'] as const) : []),
  ];
  const invalid: QueryField[] = [
    ...syntax,
    ...(skip === undefined ? (['skip'] as const) : []),
    ...(limitBad ? (['limit'] as const) : []),
    ...faults.map((fault) => fault.field),
  ];
  if (filter === 'invalid' || sort === 'invalid' || projection === 'invalid' || faultOf('syntax') !== undefined) {
    return { ok: false, code: 'query.run/syntax', message: text.run.syntax, invalid };
  }
  if (skip === undefined) {
    return { ok: false, code: 'query.run/skip', message: text.run.skip, invalid };
  }
  if (limitBad) {
    return { ok: false, code: 'query.run/limit', message: text.run.limit, invalid };
  }
  const collation = faultOf('collation');
  if (collation !== undefined) {
    return { ok: false, code: 'query.run/collation', message: collation.message, invalid };
  }
  const hint = faultOf('hint');
  if (hint !== undefined) {
    return { ok: false, code: 'query.run/hint', message: hint.message, invalid };
  }
  return {
    ok: true,
    query: {
      filter: filter ?? {},
      ...(sort === undefined ? {} : { sort }),
      ...(projection === undefined ? {} : { projection }),
      skip,
      ...(limit === undefined ? {} : { limit }),
      options: options.ok ? options.options : {},
    },
  };
}

/** Whether a failure of the server is the time limit: `MaxTimeMSExpired` (code 50) or the driver's timeout. */
export function isTimeLimit(code: string | number | undefined, message: string): boolean {
  return code === 50 || code === 'MaxTimeMSExpired' || /MaxTimeMSExpired|exceeded time limit|timed out/i.test(message);
}

/** The error line of a failure: the time limit with the seconds and the name of the setting, or the server's own words. */
export function failureLine(
  failure: { readonly code?: string | number; readonly message: string },
  timeLimitMs: number,
): ErrorLine {
  if (isTimeLimit(failure.code, failure.message)) {
    return { message: text.run.timeLimit(Math.round(timeLimitMs / 1000)), details: failure.message, runAgain: true };
  }
  return { message: failure.message, details: failure.message, runAgain: true };
}

/** The error line of a query cancelled by the user. */
export const cancelledLine: ErrorLine = { message: text.run.cancelled, runAgain: true };
