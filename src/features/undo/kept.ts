/**
 * Feature: undo.kept — after the write, an operation keeps only what the write really changed; the core decides it
 * (`core/features/src/undo/kept.rs`). The window keeps whether two fingerprints of a key differ, an expiry that only
 * counted down between two reads being no change.
 */
import type { KeyFingerprint } from './types';

/** Two expiry times closer than this are the same: two reads of an untouched key are not a change (Datardo's choice). */
export const expiryToleranceMs = 1000;

/** Whether two key fingerprints differ: their dumps, or their expiries by more than {@link expiryToleranceMs}. */
export function keysDiffer(one: KeyFingerprint | null, other: KeyFingerprint | null): boolean {
  if (one === null || other === null) {
    return one !== other;
  }
  if (one.sha1 !== other.sha1) {
    return true;
  }
  if (one.expiresAt === null || other.expiresAt === null) {
    return one.expiresAt !== other.expiresAt;
  }
  return Math.abs(one.expiresAt - other.expiresAt) > expiryToleranceMs;
}
