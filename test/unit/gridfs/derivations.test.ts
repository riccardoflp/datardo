import { describe, expect, it } from 'vitest';
import { sizeText } from '../../../src/features/gridfs/size-text';

describe('gridfs.size-text', () => {
  it.each([
    [0, '0 B'],
    [512, '512 B'],
    [1023, '1023 B'],
    [1024, '1.0 KB'],
    [1536, '1.5 KB'],
    [10_199, '10.0 KB'],
    [10_240, '10 KB'],
    [261_120, '255 KB'],
    [734_003, '717 KB'],
    [4_194_304, '4.0 MB'],
    [2_254_857_830, '2.1 GB'],
  ])('writes %i bytes as %s', (bytes, shown) => {
    expect(sizeText(bytes)).toBe(shown);
  });
});
