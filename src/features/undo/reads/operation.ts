/**
 * The read of `undo.revert` and `undo.details` (their **Reads** lines, with no card of its own): an operation's file,
 * and its documents or keys as they are now. The main process answers it (app action `undo.read-operation`): it reads
 * and unzips the file, reads the documents by `_id` (batches of 1,000) or the keys with `DUMP`, `PTTL` and `TYPE`, and
 * computes their fingerprints.
 */
import type { Current } from '../changed-since';
import type { OperationRecords } from '../types';

/** What the read gives: the records (all, or the first `first`), how many there are, and how they are now. */
export type OperationRead =
  | { readonly kind: 'read'; readonly records: OperationRecords; readonly total: number; readonly current: Current }
  | { readonly kind: 'missing' };
