import { describe, expect, it } from 'vitest';
import { settleMs, unreadOnScreen } from '../../../src/features/key/details';
import { hexOf } from '../../../src/features/key/types';
import { name } from './context';

describe('key.details', () => {
  it('reads the rows on screen 150 ms after the table stops scrolling', () => {
    expect(settleMs).toBe(150);
  });

  it('does not read again rows read once', () => {
    const read = new Set([hexOf(name('a')), hexOf(name('b'))]);
    expect(unreadOnScreen([name('a'), name('c'), name('b')], read)).toEqual([name('c')]);
  });
});
