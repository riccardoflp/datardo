/**
 * Feature: history.read-writes
 *
 * What the window keeps of reading a document's writes from the oplog: a place in the oplog, where a read stopped, and
 * what a read gives the page. The core reads the oplog backwards from the newest oplog entry, in windows of time that
 * grow, until it has 100 writes, its 8 seconds are up or the oplog's first oplog entry is reached
 * (`core/features/src/history/read_writes.rs`); each read takes up where the one before stopped (**Load older**).
 */
import { type OplogPoint } from './oplog-window';
import type { RecordedOperation } from './own-writes';
import { type DocumentWrite, type JsonObject } from './types';

/** A place in the oplog: an oplog timestamp. */
export interface OplogTime {
  readonly t: number;
  readonly i: number;
}

/** Where a read stopped. */
export interface ReadStop {
  /** The oplog was read back to this timestamp: everything from it on was read. */
  readonly readBackTo: OplogTime;
  /** The oplog's first oplog entry was reached: there is nothing older to load. */
  readonly complete: boolean;
  /** A query ran out of time. */
  readonly timedOut: boolean;
}

/** What one read of the page gives. */
export type HistoryRead =
  | {
      readonly kind: 'read';
      readonly oplog: { readonly first?: OplogPoint; readonly last?: OplogPoint };
      /** The writes of the document this read found, newest first. */
      readonly writes: readonly DocumentWrite[];
      readonly stop: ReadStop;
      readonly durationMs: number;
      /** The document as it is now; `null` when it no longer exists. */
      readonly current: JsonObject | null;
      /** The operations of the undo history that wrote the document around the writes found. */
      readonly recorded: readonly RecordedOperation[];
    }
  | { readonly kind: 'refused'; readonly code: string; readonly message: string }
  | { readonly kind: 'error'; readonly message: string };
