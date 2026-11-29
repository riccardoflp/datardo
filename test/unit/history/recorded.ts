/**
 * What the unit tests of the document history and the Watch changes page build their inputs from: the replies
 * recorded from MongoDB 8.2, the writes of the document they are of, and the app's state with a MongoDB connection.
 */
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import type { DocumentWrite } from '../../../src/features/history/types';
import type { ConnectionView } from '../../../src/shared/connection';
import type { Json } from '../../../src/shared/engine-request';
import { connectionId } from '../../../src/shared/ids';
import type { AppState } from '../../../src/shared/state';
import { mongoConnection, stateWith } from '../connection/context';

const folder = join(import.meta.dirname, '..', '..', 'fixtures', 'replies');

/** A reply recorded from the test replica set, as canonical Extended JSON. */
export function recorded(name: string): Json {
  return JSON.parse(readFileSync(join(folder, `mongodb-8.2-${name}.json`), 'utf8')) as Json;
}

/** The `_id` of the document the recorded writes are of. */
export const recordedId: Json = { $oid: '65f1c0de9a7b4e00012f3a2c' };

/**
 * The writes of the recorded document, newest first, as `history.read-writes` gives them for the oplog entries it found
 * (`test/fixtures/replies/mongodb-8.2-history-read-writes.json`): insert, 3 updates, a replacement, an update in a
 * transaction, a delete.
 */
export function recordedWrites(): readonly DocumentWrite[] {
  return writes;
}

const writes: readonly DocumentWrite[] = [
  {
    t: 1795051291,
    i: 8,
    wall: 1795051291694,
    position: -1,
    op: 'd',
    o: {
      _id: {
        $oid: '65f1c0de9a7b4e00012f3a2c',
      },
    },
    session: 'UUID("66d9e4c8-a209-4f17-b96c-bd2dd5ebed1a")',
    transactionNumber: 'NumberLong(7)',
  },
  {
    t: 1795051291,
    i: 7,
    wall: 1795051291690,
    position: 0,
    op: 'u',
    o: {
      $v: {
        $numberInt: '2',
      },
      diff: {
        u: {
          status: 'shipped',
        },
      },
    },
    o2: {
      _id: {
        $oid: '65f1c0de9a7b4e00012f3a2c',
      },
    },
    group: 'transaction',
    session: 'UUID("66d9e4c8-a209-4f17-b96c-bd2dd5ebed1a")',
    transactionNumber: 'NumberLong(6)',
  },
  {
    t: 1795051291,
    i: 6,
    wall: 1795051291684,
    position: -1,
    op: 'u',
    o: {
      _id: {
        $oid: '65f1c0de9a7b4e00012f3a2c',
      },
      status: 'replaced',
      qty: {
        $numberDouble: '1.0',
      },
    },
    o2: {
      _id: {
        $oid: '65f1c0de9a7b4e00012f3a2c',
      },
    },
    session: 'UUID("66d9e4c8-a209-4f17-b96c-bd2dd5ebed1a")',
    transactionNumber: 'NumberLong(5)',
  },
  {
    t: 1795051291,
    i: 5,
    wall: 1795051291680,
    position: -1,
    op: 'u',
    o: {
      $v: {
        $numberInt: '2',
      },
      diff: {
        sitems: {
          a: true,
          l: {
            $numberInt: '2',
          },
        },
      },
    },
    o2: {
      _id: {
        $oid: '65f1c0de9a7b4e00012f3a2c',
      },
    },
    session: 'UUID("66d9e4c8-a209-4f17-b96c-bd2dd5ebed1a")',
    transactionNumber: 'NumberLong(4)',
  },
  {
    t: 1795051291,
    i: 4,
    wall: 1795051291677,
    position: -1,
    op: 'u',
    o: {
      $v: {
        $numberInt: '2',
      },
      diff: {
        i: {
          address: {
            city: 'Rome',
          },
        },
        sitems: {
          a: true,
          s1: {
            u: {
              qty: {
                $numberInt: '5',
              },
            },
          },
        },
      },
    },
    o2: {
      _id: {
        $oid: '65f1c0de9a7b4e00012f3a2c',
      },
    },
    session: 'UUID("66d9e4c8-a209-4f17-b96c-bd2dd5ebed1a")',
    transactionNumber: 'NumberLong(3)',
  },
  {
    t: 1795051291,
    i: 3,
    wall: 1795051291673,
    position: -1,
    op: 'u',
    o: {
      $v: {
        $numberInt: '2',
      },
      diff: {
        d: {
          note: false,
        },
        u: {
          status: 'paid',
        },
      },
    },
    o2: {
      _id: {
        $oid: '65f1c0de9a7b4e00012f3a2c',
      },
    },
    session: 'UUID("66d9e4c8-a209-4f17-b96c-bd2dd5ebed1a")',
    transactionNumber: 'NumberLong(2)',
  },
  {
    t: 1795051291,
    i: 2,
    wall: 1795051291669,
    position: -1,
    op: 'i',
    o: {
      _id: {
        $oid: '65f1c0de9a7b4e00012f3a2c',
      },
      status: 'new',
      qty: {
        $numberInt: '1',
      },
      note: 'gift',
      items: [
        {
          sku: 'a',
          qty: {
            $numberInt: '1',
          },
        },
        {
          sku: 'b',
          qty: {
            $numberInt: '2',
          },
        },
        {
          sku: 'c',
        },
      ],
      total: {
        $numberLong: '250',
      },
    },
    o2: {
      _id: {
        $oid: '65f1c0de9a7b4e00012f3a2c',
      },
    },
    session: 'UUID("66d9e4c8-a209-4f17-b96c-bd2dd5ebed1a")',
    transactionNumber: 'NumberLong(1)',
  },
];

/** Local, which allows writes; Production, which is read-only. */
export const local: ConnectionView = mongoConnection();
export const production: ConnectionView = mongoConnection({
  id: connectionId('c-production'),
  name: 'Production',
  readOnly: true,
});

/** The app's state with Local and Production connected to a MongoDB server of this topology and version, or not. */
export function mongoState(
  topology: 'standalone' | 'replica-set' | 'sharded' | 'unknown' = 'replica-set',
  version = '8.2.5',
): AppState {
  const base = stateWith([local, production]);
  if (topology === 'unknown') {
    return base;
  }
  const server = { engine: 'mongodb', product: 'MongoDB', version, topology: { kind: topology } } as const;
  const live = {
    [local.id]: { state: 'connected' as const, server },
    [production.id]: { state: 'connected' as const, server },
  };
  return { ...base, connections: { ...base.connections, live } } as unknown as AppState;
}
