import { describe, expect, it } from 'vitest';
import { countText, sizeText, withCounts } from '../../../src/features/tree/count';

describe('tree.count', () => {
  it('writes a number under 10,000 with separators: 0, 980, 1,204', () => {
    expect([0, 980, 1204, 9999].map(countText)).toEqual(['0', '980', '1,204', '9,999']);
  });

  it('writes from 10,000 in thousands, millions or billions: 12.3K, 120K, 1.3M, 2B', () => {
    expect([12_300, 120_000, 1_260_000, 2_000_000_000, 10_000, 99_960, 999_600].map(countText)).toEqual([
      '12.3K',
      '120K',
      '1.3M',
      '2B',
      '10K',
      '100K',
      '1M',
    ]);
  });

  it('writes a size by 1,024 with one decimal except for B: 512 B, 1.5 KB, 1.0 GB; 0 is not written', () => {
    expect([512, 1536, 1_073_741_824, 0].map(sizeText)).toEqual(['512 B', '1.5 KB', '1.0 GB', '']);
  });

  it('the key counts of Redis are written by the same rule', () => {
    expect(countText(1_204_000)).toBe('1.2M');
  });

  it('keeps the counts of the other databases', () => {
    const before = { 'shop.orders': 3, 'shop.gone': 1, 'media.fs.files': 2 };
    expect(withCounts(before, 'shop', { orders: 4 })).toEqual({ 'media.fs.files': 2, 'shop.orders': 4 });
  });
});
