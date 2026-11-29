/**
 * One search, from **Search** to its end, as the page follows it: whether a collection's read has ended and whether
 * the search still runs. The events of a search are followed in the core (`core/features/src/search/model/run.rs`).
 */
import type { CollectionScan, SearchRun } from '../types';

/** Whether a collection's read has ended: read, read up to **Read**, failed or stopped. */
export function isScanOver(scan: CollectionScan): boolean {
  return scan.state.kind !== 'waiting' && scan.state.kind !== 'reading';
}

/** Whether the search still runs. */
export function isRunning(run: SearchRun): boolean {
  return run.state === 'listing' || run.state === 'searching';
}
