import { describe, expect, it } from 'vitest';
import { overheadRows } from '../../../src/features/server/memory';
import { statNumber, tablesBytes } from '../../../src/features/server/read-memory';
import { memoryStatsOf } from './context';

describe('server.read-memory', () => {
  it('db.0 with 72,000 and 4,000 gives 76,000 bytes of tables for db0', () => {
    const stats = memoryStatsOf([
      'db.0',
      [
        ['overhead.hashtable.main', 72000],
        ['overhead.hashtable.expires', 4000],
      ],
    ]);
    expect(tablesBytes(stats.databases[0] ?? { database: 0 })).toBe(76000);
    expect(overheadRows(stats).at(-1)).toEqual({ part: 'Tables of db0', size: '74.2 KB', tooltip: '76,000 bytes' });
  });

  it('on a Redis 6.2 server there is no value for the functions, and its row shows —', () => {
    const stats = memoryStatsOf(['lua.caches', 0]);
    expect(statNumber(stats, 'functions.caches')).toBeUndefined();
    expect(overheadRows(stats).find((row) => row.part === 'Functions')).toEqual({ part: 'Functions', size: '—' });
  });
});
