/**
 * Feature: server.rank-keys
 *
 * The ranking `server.largest-keys` shows, as the core ranks it (`core/features/src/server/rank_keys.rs`): the keys
 * that take the most memory, the largest first, and how many keys were examined, skipped and failed.
 */

/** A key of the ranking: its name as bytes and the bytes `MEMORY USAGE` answered. */
export interface RankedKey {
  readonly name: Uint8Array;
  readonly bytes: number;
}

/** The ranking so far: the largest keys, and how many keys were examined, skipped (gone) and failed. */
export interface Ranking {
  readonly keys: readonly RankedKey[];
  readonly examined: number;
  readonly skipped: number;
  readonly failed: number;
}

/** No key examined yet. */
export const emptyRanking: Ranking = { keys: [], examined: 0, skipped: 0, failed: 0 };
