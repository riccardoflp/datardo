import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import * as findCollections from '../../../src/features/palette/find-collections';
import {
  afterPage,
  parse as parseScan,
  scanStart,
  wantedKeys,
  type KeysWanted,
} from '../../../src/features/palette/find-keys';
import { mongoReply } from '../connection/replies';

/** The `SCAN` reply recorded from Redis 7.4, as the engine gives it: the cursor and the names, as bytes. */
function recordedScan(): readonly unknown[] {
  const file = join(import.meta.dirname, '..', '..', 'fixtures', 'replies', 'redis-7.4-scan.json');
  const recorded = JSON.parse(readFileSync(file, 'utf8')) as { cursor: string; keys: string[] };
  const bytes = (text: string): Uint8Array => Uint8Array.from(Buffer.from(text, 'base64'));
  return [[bytes(recorded.cursor), recorded.keys.map(bytes)]];
}

function wanted(typed: string): KeysWanted {
  const found = wantedKeys(typed);
  if (found === undefined) {
    throw new Error(`${typed} is not scanned.`);
  }
  return found;
}

describe('palette.find-collections', () => {
  it('reads the databases of the reply recorded from MongoDB 8.2, sorted by name', () => {
    expect(findCollections.parse([mongoReply('mongodb-8.2-listDatabases')], { connection: 'local' })).toEqual({
      kind: 'databases',
      databases: ['admin', 'config', 'goto_shop', 'local'],
    });
  });

  it('the collections fs.files and fs.chunks are one row, the bucket fs; a view is a view', () => {
    const found = findCollections.parse([mongoReply('mongodb-8.2-listCollections')], {
      connection: 'local',
      databases: ['goto_shop'],
    });
    expect(found).toEqual({
      kind: 'collections',
      more: false,
      names: [
        { database: 'goto_shop', name: 'fs', kind: 'bucket' },
        { database: 'goto_shop', name: 'order_items', kind: 'collection' },
        { database: 'goto_shop', name: 'orders', kind: 'collection' },
        { database: 'goto_shop', name: 'system.views', kind: 'collection' },
        { database: 'goto_shop', name: 'big_orders', kind: 'view' },
      ],
    });
  });

  it('the names are read again when Go to opens more than 5 minutes after the last read', () => {
    expect(findCollections.isStale(undefined, 0)).toBe(true);
    expect(findCollections.isStale({ names: [], more: false, at: 0 }, 60_000)).toBe(false);
    expect(findCollections.isStale({ names: [], more: false, at: 0 }, 5 * 60_000 + 1)).toBe(true);
  });
});

describe('palette.find-keys', () => {
  it('reads the cursor and the names of the reply recorded from Redis 7.4, a name that is not text included', () => {
    const page = parseScan(recordedScan());
    expect(page.cursor).toBe('0');
    expect(page.keys.map((key) => Buffer.from(key).toString('latin1')).sort()).toEqual([
      'orders:41',
      'orders:42',
      'ordÿ',
    ]);
  });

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
