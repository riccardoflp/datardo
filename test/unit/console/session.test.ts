import { describe, expect, it } from 'vitest';
import { promptOf } from '../../../src/features/console/session';
import type { ConsoleSession } from '../../../src/features/console/types';

const word = (text: string): Uint8Array => new TextEncoder().encode(text);

describe('console.session', () => {
  it('writes the prompt of the database, of a transaction with its commands queued, and of a rejected one', () => {
    const db0: ConsoleSession = { database: 0, watching: false, protocol: 3 };
    expect(promptOf(db0)).toBe('db0>');
    expect(promptOf({ ...db0, database: 3 })).toBe('db3>');
    const queued = [
      [word('SET'), word('a'), word('1')],
      [word('INCR'), word('a')],
    ];
    expect(promptOf({ ...db0, transaction: { queued, rejected: false } })).toBe('db0 (MULTI, 2 queued)>');
    expect(promptOf({ ...db0, transaction: { queued: [], rejected: true } })).toBe('db0 (MULTI, rejected)>');
  });
});
