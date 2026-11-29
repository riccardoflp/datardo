/**
 * Feature: history.oplog-window
 *
 * What the window keeps of reading the oplog's first and last oplog entry: a place in the oplog, the refusals of the
 * area, and the facts of an error of the server. The core checks that the writes of a document can be read from an
 * oplog, and reads them (`core/features/src/history/oplog_window.rs`).
 */
/** One oplog entry's place in time: its timestamp, and its wall clock time (or the seconds of its timestamp). */
export interface OplogPoint {
  readonly t: number;
  readonly i: number;
  /** In milliseconds since 1970. */
  readonly time: number;
}

/** The code and the text of an error, whatever threw it. */
export function errorFacts(error: unknown): { readonly code?: number; readonly text: string } {
  if (typeof error !== 'object' || error === null) {
    return { text: String(error) };
  }
  const record = error as Record<string, unknown>;
  const text = typeof record['message'] === 'string' ? record['message'] : '';
  return typeof record['code'] === 'number' ? { code: record['code'], text } : { text };
}
