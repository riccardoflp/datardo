import { describe, expect, it } from 'vitest';
import { nextRead, nothingRead, withReply } from '../../../src/features/advisor/parts/reading';
import { collectionBatches, scopeIndexes, type IndexesReply } from '../../../src/features/advisor/read-indexes';
import { local } from '../monitor/context';
import { collectionOf, idIndex } from './context';

const connection = local.id;

const orders = { database: 'shop', collection: 'orders' };

/** What the step `indexes` gives for shop.orders: its `_id_` index. */
const ordersIndexes: Extract<IndexesReply, { step: 'indexes' }> = {
  step: 'indexes',
  collections: [collectionOf('shop.orders', [idIndex])],
  failed: [],
};

describe('advisor.read-indexes', () => {
  it('reads the indexes of eight collections at a time', () => {
    const names = Array.from({ length: 9 }, (_, index) => ({ database: 'shop', collection: `c${String(index)}` }));
    expect(collectionBatches(names).map((each) => each.length)).toEqual([8, 1]);
  });

  it('the reads follow each other: databases, collections, the batches of indexes, then the slow operations', () => {
    const input = { connection, scope: { kind: 'connection' } as const, fallback: 'test' };
    expect(nextRead(input, nothingRead)?.args).toMatchObject({ step: 'databases', fallback: 'test' });
    let progress = withReply(nothingRead, { step: 'databases', databases: ['shop'] });
    expect(nextRead(input, progress)?.args).toMatchObject({ step: 'collections', databases: ['shop'] });
    progress = withReply(progress, { step: 'collections', collections: [orders], profiled: ['shop'] });
    expect(nextRead(input, progress)?.args).toMatchObject({ step: 'indexes', collections: [orders] });
    progress = withReply(progress, ordersIndexes);
    expect(nextRead(input, progress)).toMatchObject({
      key: 'slow',
      read: 'advisor.read-slow-operations',
      args: { connection, databases: ['shop'], profiled: ['shop'], collections: ['shop.orders'] },
    });
  });

  it('for the scope of a database, listDatabases is not sent', () => {
    const input = { connection, scope: { kind: 'database', database: 'shop' } as const, fallback: 'test' };
    expect(nextRead(input, nothingRead)?.args).toMatchObject({ step: 'collections', databases: ['shop'] });
  });

  it('puts the replies of the calls together', () => {
    const listedReply = { step: 'collections' as const, collections: [orders], profiled: ['shop'] };
    expect(scopeIndexes(['shop'], listedReply, [ordersIndexes])).toEqual({
      databases: ['shop'],
      profiled: ['shop'],
      collections: ordersIndexes.collections,
      failed: [],
    });
  });
});
