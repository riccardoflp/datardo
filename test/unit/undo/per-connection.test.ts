import { describe, expect, it } from 'vitest';
import { isVariantOffered } from '../../../src/features/undo/per-connection';
import { localConnection } from './harness';

describe('undo.per-connection', () => {
  it('offers Stop… on a connection that keeps its undo history, and Keep… on one that does not', () => {
    expect(isVariantOffered(localConnection, 'stop')).toBe(true);
    expect(isVariantOffered(localConnection, 'keep')).toBe(false);
    const stopped = { ...localConnection, keepsUndo: false };
    expect(isVariantOffered(stopped, 'keep')).toBe(true);
    expect(isVariantOffered(stopped, 'stop')).toBe(false);
  });

  it('offers neither on a read-only connection, which records nothing whatever this choice', () => {
    const readOnly = { ...localConnection, readOnly: true };
    expect(isVariantOffered(readOnly, 'stop')).toBe(false);
    expect(isVariantOffered({ ...readOnly, keepsUndo: false }, 'keep')).toBe(false);
  });
});
