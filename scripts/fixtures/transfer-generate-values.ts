/* eslint-disable max-lines -- the samples, the analyses and the answers of the fixture, as Prettier writes them. */
// Writes the fixture of the Rust tests of generated documents: node scripts/run-ts.mjs "$PWD" scripts/fixtures/transfer-generate-values.ts core/features/tests/fixtures/transfer
// then: npx prettier --write core/features/tests/fixtures/transfer/generate-values.json
/**
 * Writes what the TypeScript of `transfer.generate-values` and `transfer.generate` gives, so that the Rust port gives
 * the same JSON: the analyses `analyzeSample` makes of several sets of documents, the documents generated from them
 * (and from analyses written as `schema.analyze` would give them, with top values, histograms and lengths) for several
 * seeds, times and first `_id`s, the `ObjectId`s `newObjectIds` gives an import, and the outcomes of
 * `transfer.generate` for the answers of its unit tests.
 */
import { writeFileSync } from 'node:fs';
import { plan } from '../../src/features/transfer/generate';
import { analyzeSample } from '../../src/features/transfer/generate/sample';
import type { SchemaSummary } from '../../src/features/transfer/generate/analysis';
import { generateDocuments, newObjectIds } from '../../src/features/transfer/generate-values';
import type { JsonDocument } from '../../src/features/transfer/types';
import type { Answers } from '../../src/shared/feature';
import { connectionId } from '../../src/shared/ids';
import {
  connection,
  contextOn,
  local,
  ordersOn,
  production,
  staging,
  stateWith,
} from '../../test/unit/transfer/harness';

const out = process.argv[process.argv.length - 1] ?? '.';

const int = (value: number) => ({ $numberInt: String(value) });
const long = (value: number) => ({ $numberLong: String(value) });
const double = (value: string) => ({ $numberDouble: value });
const date = (milliseconds: number) => ({ $date: { $numberLong: String(milliseconds) } });
const oid = (hex: string) => ({ $oid: hex });
const day = 86_400_000;

const statuses = ['active', 'pending', 'closed'];
const firstNames = ['Ada', 'Lin', 'Joe', 'Kim', 'Max', 'Sam', 'Tom', 'Eva', 'Ivy', 'Noe'];

/** Documents like those of a shop: every BSON type the generator draws, fields missing and mixed. */
const orders: JsonDocument[] = Array.from({ length: 60 }, (_, index) => {
  const document: Record<string, unknown> = {
    _id: oid(`64b${(0x10000 + index * 977).toString(16).padStart(5, '0')}0000000000000001`.slice(0, 24)),
    status: statuses[index % 3],
    qty: int((index * 37) % 101),
    price: double((1 + index * 1.2375).toFixed(2)),
    at: date(1_700_000_000_000 + index * 3_600_123),
    on: date(1_700_006_400_000 - (1_700_006_400_000 % day) + (index % 9) * day),
    tags: index % 4 === 0 ? [] : statuses.slice(0, 1 + (index % 3)),
    customer: {
      name: `${firstNames[index % 10] ?? ''} Smith`,
      email: `${(firstNames[index % 10] ?? '').toLowerCase()}${String(index)}@example.org`,
      ...(index % 2 === 0 ? { phone: `+39 333 ${String(1_000_000 + index * 7919)}` } : {}),
    },
    paid: index % 5 !== 0,
    note: index % 7 === 0 ? null : `Order number ${String(index)} for the shop.`,
    code: `ORD-${String(1000 + index * 7)}`,
    total: long(index * 1_000_003),
    ratio: { $numberDecimal: (index / 7).toFixed(3) },
    ref: {
      $binary: {
        base64: Buffer.from(Array.from({ length: 16 }, (_, at) => (at * index + 3) % 256)).toString('base64'),
        subType: '04',
      },
    },
    blob: { $binary: { base64: 'AQID', subType: '00' } },
    ts: { $timestamp: { t: 1_700_000_000 + index, i: 1 } },
    pattern: { $regularExpression: { pattern: '^a', options: 'i' } },
    uuid: `0f8fad5b-d9cb-469f-a165-70867728${String(9500 + index)}`,
    site: `https://www.example.com/products/${String(index)}`,
    created: `2024-0${String(1 + (index % 9))}-1${String(index % 10)}T10:2${String(index % 10)}:00.123Z`,
    born: `199${String(index % 10)}-0${String(1 + (index % 9))}-2${String(index % 8)}`,
    v: index < 40 ? int(index) : `s${String(index)} text`,
    '10': index % 3 === 0 ? 'ten' : 'TEN',
    '2': int(index % 4),
    empty: index % 4 === 0 ? '' : 'something',
  };
  if (index % 3 === 0) {
    delete document['qty'];
  }
  if (index % 10 === 0) {
    document['extra'] = { deep: { deeper: [int(index), 'x', { y: true }] } };
  }
  return document as JsonDocument;
});

/** Many distinct strings and numbers: beyond the values kept, only the range. */
const many: JsonDocument[] = Array.from({ length: 70 }, (_, index) => ({
  _id: `user-${String(index * 13)}`,
  word: `w${String(index)}`,
  n: int(index * 3 - 50),
  x: double(String(index / 3)),
  long: long(2 ** 40 + index),
  when: date(1_600_000_000_000 + index * 1_234_567_891),
}));

/** Plain JSON values, wrappers of other kinds, `$uuid` (not a wrapper of the analysis). */
const plain: JsonDocument[] = [
  { _id: int(1), a: 'x', n: 1.5, b: true, z: null, list: [1, 2.5, 'a', null, [1]], o: { $uuid: '0f8fad5b-d9cb' } },
  { _id: int(7), a: 'y', n: 3, b: false, code: { $code: 'f()' }, low: { $minKey: 1 }, high: { $maxKey: 1 } },
  { _id: int(3), a: '', n: -2.25, sym: { $symbol: 's' }, u: { $undefined: true }, nan: double('NaN') },
  { _id: long(5), a: 'x', list: [], d: { $date: '2024-01-02T03:04:05Z' }, d2: { $date: 1_700_000_000_000 } },
];

/** The analyses of the unit tests of `transfer.generate-values`. */
const prices = Array.from({ length: 80 }, (_, index) => ({ price: double((1 + index * 1.2375).toFixed(2)) }));
const halves = Array.from({ length: 100 }, (_, index) => (index % 2 === 0 ? { qty: int(index) } : {}));
const mixed = Array.from({ length: 100 }, (_, index) => ({ v: index < 70 ? int(index) : `s${String(index)} text` }));
const midnights = Array.from({ length: 60 }, (_, index) => ({
  on: date(1_700_006_400_000 - (1_700_006_400_000 % day) + index * day),
}));
const greek = ['alpha', 'beta', 'gamma', 'delta', 'omega'].map((name) => ({ _id: name }));
const codes = Array.from({ length: 50 }, (_, index) => ({ _id: `ORD-${String(1000 + index * 7)}` }));
const emails = ['ada', 'lin', 'joe', 'kim', 'max', 'sam', 'tom', 'eva'].map((name) => ({
  email: `${name}@example.org`,
}));
const ints = [{ _id: int(1) }, { _id: int(7) }, { _id: int(3) }];

const samples: Record<string, JsonDocument[]> = {
  orders,
  many,
  plain,
  prices,
  halves,
  mixed,
  midnights,
  greek,
  codes,
  emails,
  ints,
  empty: [],
};

const analyses = Object.fromEntries(
  Object.entries(samples).map(([name, documents]) => [name, analyzeSample(documents)]),
);

/** Analyses as `schema.analyze` gives them: top values with their distinct count, histograms, lengths, no details. */
const written: Record<string, SchemaSummary> = {
  binned: {
    sampled: 500,
    fields: [
      {
        name: '_id',
        count: 500,
        of: 500,
        types: [{ type: 'long', count: 500, min: 10, max: 900 }],
      },
      {
        name: 'score',
        count: 400,
        of: 500,
        types: [
          {
            type: 'double',
            count: 300,
            min: 0.5,
            max: 99.75,
            bins: [
              { from: 0, to: 10, count: 50 },
              { from: 10, to: 50, count: 200 },
              { from: 50, to: 100, count: 50 },
            ],
            details: { decimals: 2 },
          },
          {
            type: 'int',
            count: 100,
            min: -5,
            max: 3_000_000_000,
            bins: [{ from: -5, to: 100, count: 100 }],
          },
        ],
      },
      {
        name: 'amount',
        count: 500,
        of: 500,
        types: [
          { type: 'decimal', count: 250, min: { $numberDecimal: '1.5' }, max: { $numberDecimal: '20.25' } },
          { type: 'decimal', count: 250, min: 3, max: 4, details: { decimals: 4 } },
        ],
      },
      {
        name: 'seen',
        count: 500,
        of: 500,
        types: [
          {
            type: 'date',
            count: 500,
            min: { $date: '2020-01-01T00:00:00Z' },
            max: { $date: '2024-06-30T12:00:00Z' },
            bins: [
              { from: { $date: '2020-01-01T00:00:00Z' }, to: { $date: '2022-01-01T00:00:00Z' }, count: 10 },
              { from: { $date: '2022-01-01T00:00:00Z' }, to: { $date: '2024-06-30T12:00:00Z' }, count: 30 },
            ],
            details: { dateOnly: true },
          },
        ],
      },
      {
        name: 'kind',
        count: 500,
        of: 500,
        types: [
          {
            type: 'string',
            count: 500,
            top: [
              { value: 'book', count: 300 },
              { value: 'film', count: 150 },
              { value: 'game', count: 50 },
            ],
            distinct: 3,
          },
        ],
      },
      {
        name: 'title',
        count: 500,
        of: 500,
        types: [
          {
            type: 'string',
            count: 500,
            top: [
              { value: 'The quick brown fox', count: 3 },
              { value: 'A tale of two cities', count: 2 },
              { value: 'Lord of the rings', count: 2 },
            ],
            distinct: 480,
            distinctCapped: false,
            details: { chars: { min: 5, max: 40, avg: 18 } },
          },
        ],
      },
      {
        name: 'owner',
        count: 500,
        of: 500,
        types: [
          {
            type: 'objectId',
            count: 500,
            top: [
              { value: { $oid: '5f0000000000000000000001' }, count: 2 },
              { value: { $oid: '6a0000000000000000000002' }, count: 1 },
            ],
            distinct: 499,
          },
        ],
      },
      {
        name: 'items',
        count: 500,
        of: 500,
        types: [
          {
            type: 'array',
            count: 500,
            lengths: { min: 1, max: 4, avg: 2 },
            elements: {
              name: 'items[]',
              count: 1000,
              of: 1000,
              types: [{ type: 'int', count: 1000, min: 1, max: 9 }],
            },
            details: {
              lengths: [
                { value: 1, count: 100 },
                { value: 3, count: 100 },
              ],
            },
          },
          { type: 'null', count: 0 },
        ],
      },
      {
        name: 'odd',
        count: 10,
        of: 500,
        types: [
          {
            type: 'binData',
            count: 5,
            details: { example: { $binary: { base64: 'AAECAwQFBgcICQoLDA0ODw==', subType: '04' } } },
          },
          { type: 'timestamp', count: 3 },
          { type: 'javascript', count: 2, details: { example: { $code: 'x' } } },
        ],
      },
      { name: 'never', count: 0, of: 0, types: [{ type: 'string', count: 0 }] },
    ],
  },
  stringId: {
    sampled: 20,
    fields: [
      {
        name: '_id',
        count: 20,
        of: 20,
        types: [{ type: 'string', count: 20, details: { values: [{ value: 'a', count: 20 }] } }],
      },
      {
        name: 'flag',
        count: 20,
        of: 20,
        types: [
          {
            type: 'bool',
            count: 20,
            details: {
              values: [
                { value: true, count: 19 },
                { value: false, count: 1 },
              ],
            },
          },
        ],
      },
    ],
  },
};

const now = Date.UTC(2026, 10, 19, 12, 0, 0);
const runs = [
  { seed: '42', now, count: 25 },
  { seed: 'abc', now: now + 123_456, count: 12, nextId: 1000 },
  { seed: '', now: 1_700_000_000_500, count: 8, nextId: 2 ** 31 - 2 },
];

const generations = [
  ...Object.keys(analyses).flatMap((name) =>
    runs.map((run) => ({
      analysis: name,
      ...run,
      documents: generateDocuments(analyses[name] as SchemaSummary, run.count, {
        seed: run.seed,
        now: run.now,
        ...(run.nextId === undefined ? {} : { nextId: run.nextId }),
      }),
    })),
  ),
  ...Object.keys(written).flatMap((name) =>
    runs.map((run) => ({
      analysis: name,
      ...run,
      documents: generateDocuments(written[name] as SchemaSummary, run.count * 2, {
        seed: run.seed,
        now: run.now,
        ...(run.nextId === undefined ? {} : { nextId: run.nextId }),
      }),
    })),
  ),
];

const objectIds = [
  { count: 5, now, salt: 'orders.jsonl' },
  { count: 3, now: 1_700_000_000_999, salt: '' },
  { count: 4, now: 0, salt: 'ünïcødé 😀' },
].map((each) => ({ ...each, ids: newObjectIds(each.count, each.now, each.salt) }));

/** The outcomes of `transfer.generate` for the answers of its unit tests. */
const int40 = Array.from({ length: 40 }, (_, index) => ({
  _id: int(index + 1),
  status: index % 2 === 0 ? 'active' : 'pending',
}));
const sample = analyzeSample(int40);
const contents = { buckets: [], entries: [{ name: 'orders', kind: 'collection', system: false }] };
const view = { buckets: [], entries: [{ name: 'orders', kind: 'view', system: false }] };
const here: Answers = { sample, 'how-many': '100', contents, where: 'this', seed: '42', 'largest-id': 40 };
const publishing = connection('c-local', 'Local', { publishesTo: connectionId('c-redis') });
const ordersSample = analyzeSample(orders.slice(0, 6));

const cases: { name: string; on?: string; state?: string; answers: Answers }[] = [
  { name: 'nothing', answers: {} },
  { name: 'how many', answers: { sample } },
  { name: 'empty sample', answers: { sample: { sampled: 0, fields: [] } } },
  { name: 'empty filter', answers: { args: { analysis: { sampled: 0, fields: [] }, filter: '{ a: 1 }' } } },
  { name: 'contents', answers: { sample, 'how-many': '100' } },
  { name: 'where', answers: { sample, 'how-many': '100', contents } },
  { name: 'read-only source', on: 'production', answers: { sample, 'how-many': '100' } },
  { name: 'view', answers: { sample, 'how-many': '100', contents: view } },
  {
    name: 'read-only destination',
    on: 'production',
    answers: { sample, 'how-many': '100', 'destination-connection': production.id },
  },
  {
    name: 'not connected',
    on: 'production',
    state: 'offline',
    answers: { sample, 'how-many': '100', 'destination-connection': staging.id },
  },
  { name: 'seed', answers: { ...here, seed: undefined } },
  { name: 'largest id', answers: { ...here, 'largest-id': undefined } },
  { name: 'here', answers: here },
  { name: 'two', answers: { ...here, 'how-many': '2' } },
  { name: 'drawn seed', answers: { ...here, seed: '', drawnSeed: 'abc' } },
  { name: 'timed seed', answers: { ...here, seed: '' } },
  { name: 'publishing', on: 'publishing', state: 'publishing', answers: here },
  { name: 'many', answers: { ...here, 'how-many': '20,000' } },
  { name: 'bad count', answers: { ...here, 'how-many': '0' } },
  {
    name: 'from the schema section',
    answers: {
      args: { analysis: ordersSample, filter: '{ status: "active" }' },
      'how-many': '1 000',
      contents,
      where: 'this',
      seed: ' 7 ',
    },
  },
  {
    name: 'another collection',
    answers: {
      sample: ordersSample,
      'how-many': '5',
      contents,
      where: 'another',
      'destination-connection': staging.id,
      'destination-databases': [{ name: 'shop' }, { name: 'admin' }],
      database: 'shop',
      'destination-collections': { entries: [{ name: 'orders', kind: 'collection' }] },
      collection: 'orders_generated',
      seed: 'x',
    },
  },
  {
    name: 'another existing collection',
    answers: {
      sample,
      'how-many': '3',
      contents,
      where: 'another',
      'destination-connection': staging.id,
      'destination-databases': [{ name: 'shop' }],
      database: 'shop',
      'destination-collections': { entries: [{ name: 'orders', kind: 'collection' }] },
      collection: 'orders',
      seed: '',
    },
  },
  {
    name: 'another existing collection, its largest _id read',
    answers: {
      sample,
      'how-many': '3',
      contents,
      where: 'another',
      'destination-connection': staging.id,
      'destination-databases': [{ name: 'shop' }],
      database: 'shop',
      'destination-collections': { entries: [{ name: 'orders', kind: 'collection' }] },
      collection: 'orders',
      seed: '',
      drawnSeed: 'drawn',
      'largest-id': 7.5,
    },
  },
  { name: 'largest _id null', answers: { ...here, 'largest-id': null } },
];

const connections = { local, production, publishing };
const states = {
  default: stateWith(),
  offline: stateWith(undefined, undefined, [staging]),
  publishing: stateWith([publishing]),
};

const outcomes = cases.map((each) => ({
  name: each.name,
  on: each.on ?? 'local',
  state: each.state ?? 'default',
  answers: each.answers,
  outcome: plan(
    contextOn(
      ordersOn(connections[(each.on ?? 'local') as keyof typeof connections]),
      'transfer.generate',
      states[(each.state ?? 'default') as keyof typeof states],
    ),
    each.answers,
  ),
}));

writeFileSync(
  `${out}/generate-values.json`,
  JSON.stringify({ samples, analyses, written, generations, objectIds, outcomes }, null, 2),
);
