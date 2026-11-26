/**
 * What reads through the console is given the shape of the ordinary clients (`console.reply`).
 */
import { describe, expect, it } from 'vitest';
import { redisReplyOf } from '../../../src/shared/typed-reply';

const encoder = new TextEncoder();

describe('console.reply', () => {
  it('gives what reads through the console the shape of the ordinary clients', () => {
    expect(
      redisReplyOf({
        kind: 'array',
        items: [
          { kind: 'simple', text: 'OK' },
          { kind: 'integer', value: 2n },
        ],
      }),
    ).toEqual([encoder.encode('OK'), 2]);
    expect(redisReplyOf({ kind: 'error', message: 'NOPERM' })).toEqual({ kind: 'error', message: 'NOPERM' });
  });
});
