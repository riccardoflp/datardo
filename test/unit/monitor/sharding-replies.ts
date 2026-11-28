/**
 * The events of a sharded cluster, BUILT BY HAND: the throwaway servers of the tests are a standalone server and a
 * one-member replica set, not a cluster. They follow the shapes MongoDB 8.2 documents for `config.changelog` and
 * `config.actionlog`, in canonical Extended JSON, read at {@link now}.
 */
import type { Json } from '../../../src/shared/engine-request';
import { date, int, long } from './context';

/** Events of `config.changelog` and `config.actionlog`. */
export const changelog: Json = [
  {
    _id: 'router1-2026-11-17T13:59:00.000Z-1',
    server: 'router1',
    shard: 'shard01',
    time: date('2026-11-17T13:59:00Z'),
    what: 'moveChunk.commit',
    ns: 'shop.orders',
    details: {
      min: { a: int(0) },
      max: { a: int(100) },
      from: 'shard01',
      to: 'shard02',
      counts: { cloned: long(12_400) },
    },
  },
  {
    _id: 'router1-2026-11-17T13:58:00.000Z-2',
    server: 'router1',
    shard: 'shard01',
    time: date('2026-11-17T13:58:00Z'),
    what: 'moveChunk.from',
    ns: 'shop.orders',
    details: { min: { a: int(100) }, max: { a: int(200) }, from: 'shard01', to: 'shard02', note: 'aborted' },
  },
  {
    _id: 'router1-2026-11-17T13:56:00.000Z-3',
    server: 's1a:27018',
    time: date('2026-11-17T13:56:00Z'),
    what: 'split',
    ns: 'shop.orders',
    details: {
      before: { min: { a: int(0) }, max: { a: int(100) } },
      left: { min: { a: int(0) }, max: { a: int(50) } },
      right: { min: { a: int(50) }, max: { a: int(100) } },
    },
  },
];

export const actionlog: Json = [
  {
    _id: { $oid: '000000000000000000000020' },
    server: 'cfg1',
    time: date('2026-11-17T13:57:00Z'),
    what: 'balancer.round',
    ns: '',
    details: { executionTimeMillis: int(340), errorOccured: false, candidateChunks: int(5), chunksMoved: int(1) },
  },
];
