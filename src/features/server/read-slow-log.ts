/**
 * Feature: server.read-slow-log
 *
 * The commands the server logged as slow (`SLOWLOG GET 1000`, the newest 1,000 entries, and `SLOWLOG LEN`), and the
 * threshold above which it logs (`CONFIG GET slowlog-log-slower-than`), as the core sends them
 * (`core/features/src/server/read_slow_log.rs`). The core writes `***` for the arguments that hold a password before
 * an entry goes anywhere: a server before 7.0 logs `CONFIG SET requirepass` and `MIGRATE … AUTH` with their password.
 */
import { commandLine } from '../runner/step-text';
import { type PartRead } from './types';

export { commandLine };

/** One command the server logged as slow. */
export interface SlowLogEntry {
  /** A number that grows and is not used again until the server restarts. */
  readonly id: number;
  /** When the command ran, a Unix time in seconds. */
  readonly time: number;
  /** How long it took, in microseconds. */
  readonly microseconds: number;
  /** Its arguments, each secret written `***`; an argument the server cut keeps its `... (2048 more bytes)`. */
  readonly arguments: readonly Uint8Array[];
  /** Its arguments on one line, as the runner writes a Redis step. */
  readonly command: string;
  /** The address of its client, and its name (since Redis 4.0). */
  readonly client?: string;
  readonly clientName?: string;
}

/** The entries read, and how many the server has. */
export interface SlowLogEntries {
  readonly entries: readonly SlowLogEntry[];
  /** `SLOWLOG LEN`; `undefined` when it could not be read. */
  readonly length?: number;
}

/** `slowlog-log-slower-than`, in microseconds: a positive limit, 0 for every command, a negative number for off. */
export interface SlowLogThreshold {
  readonly microseconds: number;
}

/** What a read of the slow log gives, by the part asked for. */
export interface SlowLogRead {
  readonly entries?: PartRead<SlowLogEntries>;
  readonly threshold?: PartRead<SlowLogThreshold | undefined>;
  readonly length?: PartRead<number>;
}
