/**
 * Feature: key.details
 *
 * Reads the expiry and the size of the keys the table shows, and of no other, so that a table of a hundred thousand
 * keys costs the server only what the user looks at: one pipeline of `PTTL <key>` and `MEMORY USAGE <key>` for each.
 */
import type { Json } from '../../shared/engine-request';
import type { KeyName } from './types';
import { hexOf } from './types';

/** How long after the table stops scrolling the rows on screen are read, in ms (Datardo's choice). */
export const settleMs = 150;

/** Whether `MEMORY USAGE` is sent: not again in a tab whose server refused it. */
export type SizesAsked = 'read' | 'skip';

/** What the table reads: the names on screen not read yet. */
export function detailsArgs(
  connection: string,
  database: number,
  keys: readonly KeyName[],
  sizes: SizesAsked = 'read',
): Json {
  return { connection, database, keys: keys.map(hexOf), sizes };
}

/** What was read of one key. */
export interface KeyDetails {
  readonly name: KeyName;
  /** `PTTL` answered `-2`, or the size was nil: the row is marked **gone**. */
  readonly gone: boolean;
  /** The time left in ms; `null` for a persistent key (`PTTL` `-1`). */
  readonly timeLeft?: number | null;
  /** The bytes `MEMORY USAGE` answered. */
  readonly size?: number;
}

/** What one read gave: each key's details, and whether the server reports sizes. */
export interface DetailsRead {
  readonly keys: readonly KeyDetails[];
  /** `refused`: the server refused `MEMORY USAGE`, which is not sent again in this tab. */
  readonly sizes: 'read' | 'refused' | 'skipped';
}

/** The names of the rows on screen that have not been read: what the table reads once it settles. */
export function unreadOnScreen(onScreen: readonly KeyName[], read: ReadonlySet<string>): readonly KeyName[] {
  return onScreen.filter((name) => !read.has(hexOf(name)));
}
