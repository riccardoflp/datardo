// Writes the JSON fixture of the Rust structure tests:
// node scripts/run-ts.mjs "$PWD" scripts/fixtures/structure.ts core/features/tests/fixtures/structure
// npx prettier --write core/features/tests/fixtures/structure
/**
 * Writes the fixture of the Rust port of the structure area's model: the differences `diffStructure` finds for many
 * pairs of databases (`structure.steps` is not ported yet, so the Rust tests start from them), and what the ported
 * functions give for them (the script, the commands, the order, the plan of `structure.apply`, the page), and for
 * values, indexes, collection options and failures, so that the Rust gives the same answers.
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import type { Json } from '../../src/shared/engine-request';
import { connectionId } from '../../src/shared/ids';
import { diffStructure } from '../../src/features/structure/steps';
import { differenceHead, differenceScript, structureScript } from '../../src/features/structure/script';
import { commandRequest, commandText } from '../../src/features/structure/model/commands';
import { differenceName, objectText, orderForScript } from '../../src/features/structure/model/order';
import {
  commandsText,
  confirmationLines,
  droppedCollections,
  engineStep,
  runningSteps,
  stepCounts,
} from '../../src/features/structure/model/apply-plan';
import { detailOf, groupsOf } from '../../src/features/structure/model/page';
import {
  indexDefinition,
  normalizedCollectionOptions,
  searchIndexDefinition,
} from '../../src/features/structure/model/normalize';
import { createOptions, defaultIndexName, planIndexChange } from '../../src/features/structure/model/index-change';
import { orderedText, stableText } from '../../src/features/structure/model/values';
import { documentsOf, failureOf, isMongos, isSearchUnsupported } from '../../src/features/structure/model/replies';
import type { CollectionType, JsonObject } from '../../src/features/structure/types';
import { collection, database, index, int, view, workedExample } from '../../test/unit/structure/build';

const out = process.argv[process.argv.length - 1] ?? '.';

const long = { name: { $exists: true }, email: { $exists: true }, created: { $exists: true } };

/** Pairs of databases, left and right. */
const pairs = {
  worked: [
    database([
      collection('orders', { indexes: [index('status_1', { status: int(1) })] }),
      collection('users'),
      view('recent', 'orders', [{ $sort: { date: int(-1) } }]),
      view('big', 'recent', [{ $match: { total: { $gt: int(100) } } }]),
    ]),
    database([
      collection('orders', { indexes: [index('old_1', { old: int(1) })] }),
      collection('legacy'),
      collection('users', { options: { validator: { name: { $exists: true } } } }),
    ]),
  ],
  same: [
    database([collection('orders', { indexes: [index('a_1', { a: int(1) })] })]),
    database([collection('orders', { indexes: [index('a_1', { a: int(1) })] })]),
  ],
  views: [
    database([collection('orders'), view('a_on_z', 'z_on_orders'), view('z_on_orders', 'orders')]),
    database([collection('orders')]),
  ],
  capped: [
    database([collection('orders', { options: { capped: true, size: int(4096) } })]),
    database([collection('orders'), collection('legacy_customers_of_the_old_shop', {})]),
  ],
  recreated: [
    database([
      collection('orders', {
        indexes: [index('main', { a: int(1) }, { unique: true, partialFilterExpression: long })],
      }),
    ]),
    database([collection('orders', { indexes: [index('main', { a: int(1) })] })]),
  ],
  rule7: [
    database(
      [
        collection('c', {
          options: { capped: true, size: int(4096) },
          indexes: [index('mine', { a: int(1) }, { unique: true })],
          searchIndexes: [
            { name: 'default', type: 'search', definition: { mappings: { dynamic: true } } },
            { name: 'vectors', type: 'vectorSearch', definition: { fields: [] } },
          ],
        }),
        {
          ...view('v', 'c', [{ $match: { a: int(1) } }]),
          options: { viewOn: 'c', pipeline: [{ $match: { a: int(1) } }], collation: { locale: 'fr' } },
        },
      ],
      { search: 'ok' },
    ),
    database([], { search: 'ok' }),
  ],
  inPlace: [
    database([
      collection('orders', { indexes: [index('a_1', { a: int(1) }, { hidden: true, expireAfterSeconds: int(60) })] }),
      collection('log', { options: { capped: true, size: int(8192), max: int(10) } }),
    ]),
    database([
      collection('orders', { indexes: [index('a_1', { a: int(1) }, { expireAfterSeconds: int(30) })] }),
      collection('log', { options: { capped: true, size: int(4096) } }),
    ]),
  ],
  named: [
    database([collection('orders', { indexes: [index('byStatus', { status: int(1) })] })]),
    database([collection('orders', { indexes: [index('status_1', { status: int(1) })] })]),
  ],
  sharded: [
    database([collection('orders', { shardKey: { key: { region: int(1) } } })], { sharded: true }),
    database([collection('orders'), collection('b', { shardKey: { key: { b: int(1) }, unique: true } })], {
      sharded: true,
    }),
  ],
  search: [
    database(
      [
        collection('orders', {
          searchIndexes: [
            { name: 'default', type: 'search', definition: { mappings: { dynamic: true } } },
            { name: 'kind', type: 'vectorSearch', definition: { fields: [] } },
            { name: 'gone', type: 'search', definition: { mappings: {} } },
          ],
        }),
      ],
      { search: 'ok' },
    ),
    database(
      [
        collection('orders', {
          searchIndexes: [
            { name: 'default', type: 'search', definition: { mappings: { dynamic: false } } },
            { name: 'kind', type: 'search', definition: { mappings: {} } },
            { name: 'extra', type: 'search', definition: { mappings: {} } },
          ],
        }),
      ],
      { search: 'ok' },
    ),
  ],
  types: [
    database([
      collection('a', { type: 'timeseries', options: { timeseries: { timeField: 't', granularity: 'hours' } } }),
      collection('Beta'),
      collection('alpha', { options: { collation: { locale: 'fr' } } }),
      view('w', 'a'),
    ]),
    database([
      collection('a', { type: 'timeseries', options: { timeseries: { timeField: 't', granularity: 'seconds' } } }),
      view('Beta', 'alpha'),
      collection('alpha'),
      collection('w'),
    ]),
  ],
} satisfies Record<string, readonly [ReturnType<typeof database>, ReturnType<typeof database>]>;

const connection = connectionId('c-prod');

function caseOf(differences: ReturnType<typeof workedExample>): Json {
  const ids = differences.map((difference) => difference.id);
  const first = ids[0];
  const lost = droppedCollections(runningSteps(differences, true));
  return {
    differences,
    script: structureScript(differences, { database: 'shop', left: 'dev › shop', right: 'prod › shop', drops: false }),
    scriptWithDrops: structureScript(differences, {
      database: 'shop',
      left: 'dev › shop',
      right: 'prod › shop',
      drops: true,
    }),
    order: orderForScript(differences).map((difference) => difference.id),
    each: differences.map((difference) => ({
      name: differenceName(difference),
      object: objectText(difference),
      head: differenceHead(difference),
      steps: differenceScript(difference, 'shop', false),
      stepsWithDrops: differenceScript(difference, 'shop', true),
      commands: difference.steps.flatMap((step) =>
        step.operation === undefined
          ? []
          : [{ text: commandText(step.operation, 'shop'), request: commandRequest(step.operation, 'shop') }],
      ),
      detail: detailOf(difference, { database: 'shop', drops: false }),
      detailBlocked: detailOf(difference, { database: 'shop', drops: true, applyBlocked: 'Wait.' }),
    })),
    counts: stepCounts(differences),
    commands: commandsText(differences, false),
    drops: commandsText(differences, true),
    lost,
    confirmation: confirmationLines(differences, false, []),
    confirmationWithDrops: confirmationLines(differences, true, lost),
    steps: runningSteps(differences, false).map((step) => engineStep(step, connection, 'shop')),
    stepsWithDrops: runningSteps(differences, true).map((step) => engineStep(step, connection, 'shop')),
    groups: groupsOf({ differences, showAll: false, folded: [] }),
    groupsAll: groupsOf({
      differences,
      showAll: true,
      folded: ['orders'],
      ...(first === undefined ? {} : { selected: first }),
      applyBlocked: 'Read-only.',
    }),
    groupsSame: groupsOf({ differences, showAll: false, chip: 'same', folded: [] }),
    groupsOnlyRight: groupsOf({ differences, showAll: false, chip: 'only-right', folded: [] }),
  } as unknown as Json;
}

const cases = Object.fromEntries(
  Object.entries(pairs).map(([name, [left, right]]) => [name, caseOf(diffStructure(left, right).differences)]),
);

const rawOptions: readonly (readonly [CollectionType, JsonObject])[] = [
  ['collection', { validator: {}, validationLevel: 'strict', validationAction: 'error', capped: false, size: int(1) }],
  ['collection', { capped: true, size: int(4096), max: int(0), collation: { locale: 'fr', version: '57.1' } }],
  [
    'collection',
    {
      capped: true,
      size: int(4096),
      max: { $numberLong: '12' },
      uuid: 'x',
      changeStreamPreAndPostImages: { enabled: false },
    },
  ],
  [
    'collection',
    {
      clusteredIndex: { key: { _id: int(1) }, unique: true, v: int(2), name: '_id_' },
      changeStreamPreAndPostImages: { enabled: true },
    },
  ],
  [
    'collection',
    {
      timeseries: {
        timeField: 't',
        granularity: 'hours',
        bucketMaxSpanSeconds: int(2592000),
        bucketRoundingSeconds: int(86400),
      },
      expireAfterSeconds: null,
    },
  ],
  ['collection', { timeseries: { timeField: 't', bucketMaxSpanSeconds: int(60) }, validator: { a: int(1) } }],
  ['view', { viewOn: 'orders', collation: { locale: 'fr', version: '1' } }],
  ['view', { viewOn: 'orders', pipeline: [{ $match: {} }], validator: { a: int(1) } }],
];

const rawIndexes: readonly JsonObject[] = [
  { v: int(2), key: { _id: int(1) }, name: '_id_' },
  { v: int(2), key: { status: int(1) }, name: 'status_1', background: true, ns: 'shop.orders', unique: false },
  {
    v: int(2),
    key: { a: int(1), b: { $numberDouble: '-1.0' } },
    name: 'main',
    unique: true,
    sparse: false,
    hidden: false,
    collation: { locale: 'fr', version: '57.1' },
  },
  {
    v: int(2),
    key: { _fts: 'text', _ftsx: int(1), sku: int(1) },
    name: 'title_text_body_text',
    weights: { title: int(1), body: int(3) },
    default_language: 'english',
    language_override: 'language',
    textIndexVersion: int(3),
  },
  {
    v: int(2),
    key: { _fts: 'text', _ftsx: int(1) },
    name: 'all',
    weights: { title: int(1) },
    default_language: 'french',
    language_override: 'lang',
  },
  { v: int(2), key: { loc: '2dsphere' }, name: 'loc_2dsphere', '2dsphereIndexVersion': int(3) },
  {
    v: int(2),
    key: { a: int(1) },
    name: 'ttl',
    expireAfterSeconds: { $numberLong: '60' },
    partialFilterExpression: { a: { $gt: int(0) } },
  },
  { v: int(2), key: 'nope', name: 'bad' },
  { v: int(2), key: { a: int(1) } },
];

const rawSearchIndexes: readonly JsonObject[] = [
  { id: '1', name: 'default', type: 'search', latestDefinition: { mappings: { dynamic: true } } },
  { id: '2', name: 'vectors', latestDefinition: { fields: [{ type: 'vector' }] } },
  { id: '3', name: 'both', type: '', latestDefinition: { fields: [], mappings: {} } },
  { id: '4', name: 'none' },
  { id: '5', type: 'search' },
];

const indexPairs = [
  [index('a_1', { a: int(1) }), index('a_1', { a: { $numberDouble: '1.0' } })],
  [index('a_1', { a: int(1) }, { hidden: true }), index('a_1', { a: int(1) })],
  [
    index('a_1', { a: int(1) }, { expireAfterSeconds: int(60) }),
    index('a_1', { a: int(1) }, { expireAfterSeconds: int(30) }),
  ],
  [index('a_1', { a: int(1) }), index('a_1', { a: int(1) }, { expireAfterSeconds: int(30) })],
  [index('a_1', { a: int(1) }, { expireAfterSeconds: int(60) }), index('a_1', { a: int(1) })],
  [index('a_1', { a: int(1) }, { unique: true }), index('a_1', { a: int(1) })],
  [index('main', { a: int(1), b: int(1) }), index('main', { b: int(1), a: int(1) })],
  [index('one', { a: int(1) }), index('two', { a: int(1) }, { v: int(2), ns: 'x', background: false })],
  [index('t', { title: 'text' }, { weights: { title: int(1) } }), index('t', { title: 'text' })],
  [index('t', { title: 'text' }, { weights: { title: int(2) } }), index('t', { title: 'text' })],
  [
    index('h', { a: int(1) }, { hidden: false, sparse: false }),
    index('h', { a: int(1) }, { hidden: true, collation: { locale: 'fr' } }),
  ],
] as const;

const values: readonly Json[] = [
  null,
  { b: int(1), a: [int(2), { $numberLong: '3' }, 4.5, 'x', true, null], c: { $numberDecimal: '1.5' } },
  { $date: { $numberLong: '0' } },
  { z: { y: { x: 1 } }, é: 'ü', 'quote"': '\n' },
  { $numberDouble: 'NaN' },
  [{ $numberDouble: '-0.0' }, 1e21, 0.1],
];

const failures: readonly unknown[] = [
  { kind: 'error', message: '$listSearchIndexes stage is only supported on MongoDB Atlas' },
  {
    kind: 'error',
    message:
      'Using Atlas Search Database Commands and the $listSearchIndexes aggregation stage requires additional configuration.',
    code: 31082,
  },
  { kind: 'error', message: "Unrecognized pipeline stage name: '$listSearchIndexes'", code: 40324 },
  { kind: 'error', message: 'Error connecting to Search Index Management service.', code: 31082 },
  { kind: 'error', message: 'boom', code: 508 },
  { kind: 'error', message: 'boom', code: 59 },
  { kind: 'error', message: 'not authorized on shop' },
  { kind: 'error', message: 'MONGOT is down' },
  { kind: 'error', message: 'ſearch index commands are not ſupported' },
  { kind: 'error', message: 'only supported with Atlas' },
  { kind: 'error', message: 'only supported in Atlas' },
  { kind: 'error', message: 'x', code: '59' },
  { ok: 1 },
  'text',
];

const replies: readonly unknown[] = [
  [{ a: 1 }, 2, { $oid: '65f1c0de65f1c0de65f1c0de' }, null, [3]],
  { cursor: { firstBatch: [{ a: 1 }, 'x', { b: { c: 2 } }] } },
  { cursor: { firstBatch: 'x' } },
  { cursor: [] },
  { msg: 'isdbgrid' },
  { kind: 'error', message: 'down', msg: 'isdbgrid' },
  null,
];

const fixture = {
  cases,
  options: rawOptions.map(([type, raw]) => ({ type, raw, normalized: normalizedCollectionOptions(type, raw) })),
  indexes: rawIndexes.map((raw) => ({ raw, definition: indexDefinition(raw) ?? null })),
  searchIndexes: rawSearchIndexes.map((raw) => ({ raw, definition: searchIndexDefinition(raw) ?? null })),
  indexChanges: indexPairs.map(([current, next]) => ({
    current,
    next,
    change: planIndexChange(current, next),
    name: defaultIndexName(next.keys),
    createOptions: createOptions(current),
  })),
  values: values.map((value) => ({ value, stable: stableText(value), ordered: orderedText(value) })),
  failures: failures.map((reply) => {
    const failure = failureOf(reply);
    return {
      reply: reply as Json,
      failure: failure === undefined ? null : failure,
      unsupported: failure === undefined ? null : isSearchUnsupported(failure),
    };
  }),
  replies: replies.map((reply) => ({ reply: reply as Json, documents: documentsOf(reply), mongos: isMongos(reply) })),
};

mkdirSync(out, { recursive: true });
writeFileSync(`${out}/model.json`, `${JSON.stringify(fixture, null, 2)}\n`);
