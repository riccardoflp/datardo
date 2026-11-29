/**
 * Feature: key.scan
 *
 * What the window keeps of a scan of a keys tab, which the core carries call after call (`core/features/src/key/scan.rs`,
 * D84): the rows found, where the scan is and how its run ended, as each step comes. The core lists the keys with
 * `SCAN <cursor> MATCH <pattern> TYPE <type> COUNT 500`, never `KEYS` (R9.3); the window draws what it found.
 */
import type { KeyName, KeyType } from './types';

/** What `SCAN` asks the server to look at in one call (Datardo's choice). */
export const scanCount = 500;

/** A row of the scan: a key, its type when known, and whether it is gone. */
export interface ScanRow {
  readonly name: KeyName;
  readonly type?: KeyType;
  readonly gone?: boolean;
}

/** A scan of the keys tab: the rows found, where it is, and how it ended. */
export interface ScanState {
  readonly rows: readonly ScanRow[];
  readonly cursor: string;
  /** What `DBSIZE` answered when the scan started. */
  readonly total?: number;
  /** The calls of the whole scan, which say how much was scanned. */
  readonly calls: number;
  /** The calls and the keys found of the run in progress. */
  readonly run: { readonly calls: number; readonly found: number };
  /** `complete`: the cursor came back 0; `stopped`: the run found 500 keys or made 200 calls. */
  readonly ended?: 'complete' | 'stopped';
}

/** The table holds at most this many keys (Datardo's choice): **Scan more** is disabled there. */
export const mostKeys = 100_000;

/** The keys scanned, about: the calls made times 500, never more than `DBSIZE`. */
export function scannedAbout(state: ScanState): number {
  const scanned = state.calls * scanCount;
  return state.total === undefined ? scanned : Math.min(scanned, state.total);
}
