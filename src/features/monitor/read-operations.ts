/**
 * Feature: monitor.read-operations
 *
 * A row of the Operations section, as the core reads it from `currentOp`
 * (`core/features/src/monitor/read_operations.rs`).
 */
import type { Json } from '../../shared/engine-request';

/** An operation in progress on the server (glossary, "server operation"). */
export interface ServerOperation {
  /** A number; through a mongos, the text it gives, such as `shard01:4721`. */
  readonly opid?: number | string;
  readonly type: string;
  readonly namespace: string;
  /** How long it has run, in microseconds; absent for an idle connection that says nothing. */
  readonly microseconds?: number;
  readonly active: boolean;
  readonly client?: string;
  readonly application?: string;
  readonly description?: string;
  /** The users, as `name@database` joined by `, `. */
  readonly users?: string;
  readonly plan?: string;
  readonly waitingForLock: boolean;
  /** The command on one line, at most 300 characters then `…`; the operation's `msg` when it has no command. */
  readonly command: string;
  /** An operation without a client's address. */
  readonly system: boolean;
  /** The whole `currentOp` document, for the inspector island. */
  readonly record: Json;
}
