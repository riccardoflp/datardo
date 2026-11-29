import { describe, expect, it } from 'vitest';
import * as findCollections from '../../../src/features/palette/find-collections';
import { afterPage, scanStart, wantedKeys, type KeysWanted } from '../../../src/features/palette/find-keys';

function wanted(typed: string): KeysWanted {
  const found = wantedKeys(typed);
  if (found === undefined) {
    throw new Error(`${typed} is not scanned.`);
  }
  return found;
}

describe('palette.find-collections', () => {
  it('the names are read again when Go to opens more than 5 minutes after the last read', () => {
    expect(findCollections.isStale(undefined, 0)).toBe(true);
    expect(findCollections.isStale({ names: [], more: false, at: 0 }, 60_000)).toBe(false);
    expect(findCollections.isStale({ names: [], more: false, at: 0 }, 5 * 60_000 + 1)).toBe(true);
  });
});

describe('palette.find-keys', () => {
  it('no more than 20 keys are listed, whatever the scan finds', () => {
    const names = Array.from({ length: 50 }, (_, index) => new TextEncoder().encode(`session:${String(index)}`));
    const progress = afterPage(scanStart, { cursor: '99', keys: names }, wanted('sess'));
    expect(progress).toMatchObject({ ended: 'stopped' });
    expect(progress.keys).toHaveLength(20);
  });

  it('the other words typed are checked on the names that come back', () => {
    const names = ['session:a1', 'session:b2'].map((name) => new TextEncoder().encode(name));
    const progress = afterPage(scanStart, { cursor: '0', keys: names }, wanted('sess b2'));
    expect(progress.keys.map((key) => new TextDecoder().decode(key))).toEqual(['session:b2']);
  });
});
