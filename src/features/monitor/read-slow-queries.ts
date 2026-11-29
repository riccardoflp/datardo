/**
 * Feature: monitor.read-slow-queries
 *
 * The arguments of the read of the slow operations, of the profiler of a database or of the "Slow query" lines of
 * the server log, and what it gives with the profiler's level and the server's threshold: {@link slowQueriesArgs}
 * makes `{ connection, source, database, since }`, `since` the instant of **Since** in milliseconds since 1970, absent
 * for **All**. The core reads them (`core/features/src/monitor/read_slow_queries.rs`).
 */
import type { Json } from '../../shared/engine-request';
import type { ConnectionId } from '../../shared/ids';
import { type PartRead } from './parts/failure';
import { type SlowQuery, type SlowQuerySource } from './types';

/** How many operations of the profiler are kept: one more is asked, which only says that there are more. */
export const mostProfilerOperations = 1000;

/** The threshold a server has when it reports none, in milliseconds. */
export const defaultSlowMs = 100;

/** The level and the threshold of the profiler of a database (glossary, "profiler"). */
export interface ProfilerState {
  /** 0 off, 1 slow operations, 2 every operation: the database's own. */
  readonly level: number;
  /** The threshold, in milliseconds: the server's. */
  readonly slowMs: number;
}

/** The slow operations read, the most recent first. */
export interface SlowQueriesList {
  readonly operations: readonly SlowQuery[];
  /** Whether the profiler has more than the 1,000 kept. */
  readonly more: boolean;
  /** Whether the server log has dropped older lines. */
  readonly olderLinesDropped: boolean;
}

/** What the read gives: the profiler's state and the operations, each read or failed alone. */
export interface SlowQueriesRead {
  readonly source: SlowQuerySource;
  readonly database?: string;
  readonly profiler: PartRead<ProfilerState>;
  /** Absent when only the profiler's state was asked for (`only: "profiler"`). */
  readonly operations?: PartRead<SlowQueriesList>;
}

/** The arguments of the read, with **Since** as minutes before `now` (0 for **All**). */
export function slowQueriesArgs(input: {
  readonly connection: ConnectionId;
  readonly source: SlowQuerySource;
  readonly database?: string;
  readonly sinceMinutes: number;
  readonly now: number;
}): Json {
  return {
    connection: input.connection,
    source: input.source,
    ...(input.database === undefined ? {} : { database: input.database }),
    ...(input.sinceMinutes > 0 ? { since: input.now - input.sinceMinutes * 60_000 } : {}),
  };
}
