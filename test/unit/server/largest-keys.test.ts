import { describe, expect, it } from 'vitest';
import { keyName, searchLine, type LargestKeysSearch } from '../../../src/features/server/largest-keys';
import { largestKeysView } from '../../../src/features/server/memory';
import type { Ranking } from '../../../src/features/server/rank-keys';
import { parse as parseInfo } from '../../../src/features/server/read-info';
import { hexOf } from '../../../src/features/server/types';
import { unavailableSentence } from '../../../src/features/server/unavailable';
import { bytes, cacheLocal, cacheProduction } from './context';

// The calls of the search and what they give are the core's (`mod server_largest_keys` of
// `core/features/src/server/largest_keys.rs`); here, what the page draws from what it was sent.

/** The ranking of the keys `k1` … `k<count>`, whose size is their number: the 100 largest. */
function ranking(count: number, more: Partial<Ranking> = {}): Ranking {
  const keys = Array.from({ length: Math.min(100, count) }, (_, index) => {
    const size = count - index;
    return { name: bytes(`k${String(size)}`), bytes: size };
  });
  return { keys, examined: count, skipped: 0, failed: 0, ...more };
}

/** A search as the page keeps it from what the core sent. */
function search(more: Partial<LargestKeysSearch> = {}): LargestKeysSearch {
  return { database: 0, aboutKeys: 1_204_311, ranking: ranking(0), returned: 0, runMs: 0, calls: 1, ...more };
}

describe('server.largest-keys', () => {
  it('while it runs the line says how far it is and Find largest keys waits; every key examined says so with the time', () => {
    expect(searchLine(search({ returned: 12_500 }))).toBe(
      'Finding the largest keys of db0 — 12,500 of about 1,204,311 keys',
    );
    expect(searchLine(search({ aboutKeys: 12_500, returned: 12_500, runMs: 250, ended: 'all' }))).toBe(
      'Examined all 12,500 keys of db0 in 0.3 s.',
    );
    const running = largestKeysView({ connection: cacheLocal, databases: [], search: search({ returned: 500 }) });
    expect(running.find).toMatchObject({ enabled: false });
    expect(running.more).toBeUndefined();
  });

  it('on 1,204,311 keys it stops at 100,000, with 100 rows and the line of a bound reached', () => {
    const types = Object.fromEntries(ranking(100_000).keys.map((key) => [hexOf(key.name), 'string']));
    const found = search({ ranking: ranking(100_000), returned: 100_000, runMs: 2000, ended: 'bound', types });
    expect(searchLine(found)).toBe(
      'Examined 100,000 of about 1,204,311 keys of db0 in 2.0 s. Larger keys may be among the others.',
    );
    const shown = largestKeysView({ connection: cacheLocal, databases: [], search: found });
    expect(shown.table?.rows).toHaveLength(100);
    expect(shown.table?.rows[0]).toMatchObject({
      rank: 1,
      key: 'k100000',
      type: 'string',
      memoryTooltip: '100,000 bytes',
    });
    expect(shown.more).toMatchObject({ label: 'Examine 100,000 more', element: 'server.largest-keys@toolbar' });
  });

  it('a search that reaches 30 seconds stops with the same line and its own count', () => {
    const found = search({ ranking: ranking(15_500), returned: 15_500, runMs: 31_000, ended: 'bound' });
    expect(searchLine(found)).toBe(
      'Examined 15,500 of about 1,204,311 keys of db0 in 31.0 s. Larger keys may be among the others.',
    );
  });

  it('Cancel after 37,500 keys leaves the table with the ranking of those 37,500, and Examine 100,000 more', () => {
    const stopped = search({ ranking: ranking(37_500), returned: 37_500, ended: 'cancelled' });
    expect(searchLine(stopped)).toBe('Stopped after 37,500 of about 1,204,311 keys of db0.');
    const shown = largestKeysView({ connection: cacheLocal, databases: [], search: stopped });
    expect(shown.table?.rows[0]).toMatchObject({ key: 'k37500' });
    expect(shown.more).toBeDefined();
  });

  it('a key the user may not read is counted, and the line says so', () => {
    const found = search({ aboutKeys: 2, ranking: ranking(1, { failed: 1 }), returned: 2, runMs: 1000, ended: 'all' });
    expect(searchLine(found)).toBe(
      'Examined all 2 keys of db0 in 1.0 s. 1 key could not be measured: the user of this connection may not read them.',
    );
  });

  it('a command the server refused shows its sentence, and no Examine 100,000 more', () => {
    const error = "NOPERM User app has no permissions to run the 'memory|usage' command";
    const refused = search({ ended: 'unavailable', unavailable: unavailableSentence('MEMORY USAGE', error) });
    expect(searchLine(refused)).toMatch(/^MEMORY USAGE needs a user that may run it: /u);
    expect(largestKeysView({ connection: cacheLocal, databases: [], search: refused }).more).toBeUndefined();
  });

  it('a double click on a row opens the key tab of that key, on the database of the search', () => {
    const found = search({ database: 4, ranking: ranking(3), returned: 3, ended: 'all' });
    const [row] = largestKeysView({ connection: cacheLocal, databases: [], search: found }).table?.rows ?? [];
    expect(row?.open).toMatchObject({
      kind: 'start',
      feature: 'key.open',
      target: { kind: 'key', connection: cacheLocal.id, database: 4, key: bytes('k3') },
    });
    expect(row?.click).toMatchObject({ feature: 'key.inspect' });
    expect(row?.menu.map((control) => control.label)).toEqual(['Open key', 'Copy name', 'Delete key…']);
  });

  it('on Cache production the search runs, and Delete key… is left to key.delete, which refuses it', () => {
    const found = search({ ranking: ranking(3), returned: 3, ended: 'all' });
    const shown = largestKeysView({ connection: cacheProduction, databases: [], search: found });
    expect(shown.find).toMatchObject({ enabled: true });
    expect(shown.table?.rows[0]?.menu[2]).toMatchObject({ feature: 'key.delete', element: 'key.delete@row-menu' });
  });

  it('an empty database shows db0 has no keys.', () => {
    const { aboutKeys: _unknown, ...empty }: LargestKeysSearch = search({ ended: 'all' });
    expect(searchLine(empty)).toBe('db0 has no keys.');
    expect(largestKeysView({ connection: cacheLocal, databases: [], search: empty }).table).toBeUndefined();
  });

  it('the Database menu lists the databases of INFO and starts on the one with the most keys', () => {
    const info = parseInfo([bytes('# Keyspace\r\ndb0:keys=12,expires=0\r\ndb3:keys=1204311,expires=0\r\n')]);
    const databases = info.kind === 'read' ? info.value.databases : [];
    const shown = largestKeysView({ connection: cacheLocal, databases });
    expect(shown.database).toEqual({
      label: 'Database',
      value: 3,
      choices: [
        { database: 0, label: 'db0 (12 keys)' },
        { database: 3, label: 'db3 (1,204,311 keys)' },
      ],
    });
    expect(shown.find).toMatchObject({ args: { connection: cacheLocal.id, database: 3 } });
  });

  it('a key whose type was not read shows —, and a name that is not valid UTF-8 is written as the console writes a string', () => {
    const name = Uint8Array.from([0x6b, 0xff]);
    expect(keyName(name)).toBe('"k\\xff"');
    const found = search({
      ranking: { keys: [{ name, bytes: 42 }], examined: 1, skipped: 0, failed: 0 },
      ended: 'all',
    });
    const [row] = largestKeysView({ connection: cacheLocal, databases: [], search: found }).table?.rows ?? [];
    expect(row).toMatchObject({ key: '"k\\xff"', type: '—' });
  });
});
