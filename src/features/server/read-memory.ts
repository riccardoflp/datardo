/**
 * Feature: server.read-memory
 *
 * Where the server's memory goes, by its own account (`MEMORY STATS`, at every refresh), and what it advises (`MEMORY
 * DOCTOR`, when the section is chosen and with **Refresh**). The statistics are pairs of a name and a value, a map on
 * RESP3 and a flat array on RESP2; both give the same result. A name the server does not give is missing, not 0.
 */
import { type PartRead } from './types';

/** A value of `MEMORY STATS`: a number (bytes, a count, a percentage, a ratio), a text, or pairs of its own. */
export type MemoryValue = number | string | readonly (readonly [string, MemoryValue])[];

/** The tables of one database: `db.0` with `overhead.hashtable.main` and `overhead.hashtable.expires`. */
export interface DatabaseTables {
  readonly database: number;
  readonly main?: number;
  readonly expires?: number;
}

/** The statistics of the server, in the order it gave them. */
export interface MemoryStats {
  readonly values: readonly (readonly [string, MemoryValue])[];
  readonly databases: readonly DatabaseTables[];
}

/** What a read of the memory gives: the statistics, and the advice when it was asked for. */
export interface MemoryRead {
  readonly stats: PartRead<MemoryStats>;
  readonly doctor?: PartRead<string>;
}

/** A number of the statistics; `undefined` when the server does not give it. */
export function statNumber(stats: MemoryStats, name: string): number | undefined {
  const value = stats.values.find(([each]) => each === name)?.[1];
  return typeof value === 'number' ? value : undefined;
}

/** The bytes the tables of a database take: its two values added. */
export function tablesBytes(tables: DatabaseTables): number {
  return (tables.main ?? 0) + (tables.expires ?? 0);
}
