/**
 * Feature: monitor.oplog-summary
 *
 * A row of the oplog table, as the core writes it from an oplog entry (`core/features/src/monitor/oplog_summary.rs`):
 * its kind, the `_id` it is about and what it changes, at most 300 characters then `…`.
 */
import type { Json } from '../../shared/engine-request';

/** One row of the oplog table (glossary, "oplog entry"). */
export interface OplogRow {
  /** The timestamp as `seconds:increment`, which tells entries apart. */
  readonly key: string;
  /** Its `wall`, else its timestamp's seconds, in milliseconds since 1970. */
  readonly time: number;
  /** An {@link OplogKind}, or the server's own `op` for another entry. */
  readonly kind: string;
  readonly namespace: string;
  /** The `_id` in mongosh syntax. */
  readonly id?: string;
  readonly summary: string;
  /** The whole entry, for the inspector island. */
  readonly entry: Json;
}
