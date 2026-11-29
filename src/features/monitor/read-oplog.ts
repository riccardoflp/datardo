/**
 * Feature: monitor.read-oplog
 *
 * The choices of **Operation** of the oplog table and what the read gives, the rows newest first and whether there
 * are more; the core reads the oplog (`core/features/src/monitor/read_oplog.rs`).
 */
import { type OplogRow } from './oplog-summary';

/** The choices of **Operation**: all but no-ops (to start with), one kind, or everything. */
export type OplogOperation = 'all-but-noops' | 'insert' | 'update' | 'delete' | 'command' | 'noop' | 'everything';

/** What the read gives: the rows, newest first, and whether there are more. */
export interface OplogEntries {
  readonly rows: readonly OplogRow[];
  readonly more: boolean;
}
