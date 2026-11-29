/**
 * Feature: advisor.read-slow-operations
 *
 * The slow operations the server still remembers on the collections of a scope: from the profiler of each database
 * that has one, from the server log for the others. The read runs in the core
 * (`core/features/src/advisor/read_slow_operations.rs`); the window keeps the shape of its result, where an error of
 * one profiler or of the log is kept and does not fail the read. Ported from Mongoster's `src/advisor.ts › slowOps`.
 */
import type { SlowQuery } from '../monitor/types';

/** What the profiler of one database gave. */
export interface ProfilerSource {
  readonly database: string;
  /** Its level, when `{ profile: -1 }` answered. */
  readonly level?: number;
  /** The operations it gave on the collections of the scope. */
  readonly operations: number;
  /** The server's message, when its state or its operations could not be read. */
  readonly error?: string;
}

/** What the server log gave: its operations on the scope, or the server's message. */
export type LogSource =
  | { readonly kind: 'read'; readonly operations: number }
  | { readonly kind: 'failed'; readonly message: string }
  | { readonly kind: 'not-read' };

/** The slow operations of a scope and where they came from. */
export interface ScopeSlowOperations {
  readonly operations: readonly SlowQuery[];
  readonly profilers: readonly ProfilerSource[];
  readonly log: LogSource;
  /** The threshold, in milliseconds: the first one returned. */
  readonly threshold?: number;
  /** The time of the oldest operation returned, in milliseconds since 1970. */
  readonly oldest?: number;
}
