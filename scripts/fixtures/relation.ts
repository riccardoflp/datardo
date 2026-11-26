// Writes the JSON fixtures of the Rust relation tests: node scripts/run-ts.mjs "$PWD" scripts/fixtures/relation.ts core/features/tests/fixtures/relation
/**
 * Writes the fixtures of the Rust port of `relation.fields`, `relation.detect`, the drawing of the diagram
 * (`model/drawing.ts`) and its SVG file (`svg/picture.ts`): for each case, what it was given and what the TypeScript
 * gave, so that the Rust gives the same JSON and the same SVG text, byte for byte.
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { relations, relationText } from '../../src/features/relation/detect';
import { fields } from '../../src/features/relation/fields';
import { layout } from '../../src/features/relation/layout';
import { drawing, type DiagramSelection, type MovedBox } from '../../src/features/relation/model/drawing';
import { candidatesOf, lookupsOf, referenceGraph, sampledCollection } from '../../src/features/relation/model/graph';
import { diagramSvg } from '../../src/features/relation/svg/picture';
import type { Box, FoundValues, ReferenceGraph, SampledCollection } from '../../src/features/relation/types';
import type { Json } from '../../src/shared/engine-request';
import { int, long, oid, relation, sampled, shopGraph, uuid, view, withFields } from '../../test/unit/relation/context';

const out = process.argv[process.argv.length - 1] ?? '.';

/** Documents with a bit of everything: arrays of documents and of arrays, DBRefs, keys that are indexes, numbers. */
const mixed: readonly Json[] = [
  {
    _id: oid('a1'),
    '10': 'ten',
    '2': 'two',
    name: 'Ada',
    owner: { $ref: 'users', $id: oid('b1') },
    seller: { $ref: 'users', $id: 7, $db: 'crm' },
    items: [{ productId: 'P-1', qty: int(2), price: { $numberDouble: '1.5' } }, [1, 2], 'loose', 3],
    tags: [oid('c1'), oid('c2'), oid('c1')],
    nested: { deep: { deeper: { uuid: uuid('0123456789abcdef0123456789abcdef') } }, '0': 'first' },
    when: { $date: { $numberLong: '1700000000000' } },
    nothing: null,
    big: long('9007199254740993'),
    plain: 12.5,
    whole: 3,
    empty: [],
  },
  { _id: oid('a2'), name: 'Grace', owner: [{ $ref: 'users', $id: oid('b2') }], items: [], whole: { $numberLong: '3' } },
  { _id: 'odd', name: 7, tags: oid('c3'), nested: 'flat' },
  'not a document',
  [1, 2],
];

const shop: ReferenceGraph = shopGraph;

function twentyFields(): ReferenceGraph {
  const paths = ['_id', ...Array.from({ length: 17 }, (_, at) => `f${String(at)}`), 'customerId', 'productId'];
  return {
    database: 'shop',
    sample: 100,
    collections: [
      withFields('customers', ['_id']),
      { ...withFields('orders', paths), documents: 1204 },
      withFields('products', ['_id']),
    ],
    relations: [relation('orders.customerId', 'customers._id'), relation('orders.productId', 'products._id')],
  };
}

function rich(): ReferenceGraph {
  const people = sampled('people & <friends>', [
    { _id: oid('1'), parentId: oid('2'), 'name"quoted': 'x', address: { city: 'Turin', zip: '10100' } },
    { _id: oid('2'), parentId: null, tags: [{ tagId: 'T-1' }] },
  ]);
  return {
    database: 'crm',
    sample: 500,
    collections: [
      { ...people, documents: 12_345_678 },
      { ...sampled('tags', [{ _id: 'T-1' }], ['code']), documents: 0 },
      { name: 'secrets', view: false, sampled: 0, fields: [], unique: [], unreadable: 'not authorized' },
      view('recent', 'people & <friends>'),
    ],
    relations: [
      relation('people & <friends>.parentId', 'people & <friends>._id', { found: 3, lookedUp: 7 }),
      relation('people & <friends>.tags.tagId', 'tags._id', { fieldLabel: 'tags[].tagId', several: true }),
      relation('people & <friends>.owner', 'tags._id', { kind: 'dbref', found: 0, lookedUp: 0 }),
      relation('recent', 'people & <friends>', { kind: 'view', field: '', fieldLabel: '', toField: '' }),
      relation('ghost.ref', 'tags._id'),
    ],
  };
}

interface DrawingCase {
  readonly name: string;
  readonly graph: ReferenceGraph;
  readonly keysOnly: boolean;
  readonly moved: readonly MovedBox[];
  readonly selection?: DiagramSelection;
}

const drawingCases: readonly DrawingCase[] = [
  { name: 'shop', graph: shop, keysOnly: false, moved: [] },
  { name: 'shop keys only', graph: shop, keysOnly: true, moved: [] },
  { name: 'shop moved', graph: shop, keysOnly: false, moved: [{ name: 'orders', left: 512.345, top: -40.5 }] },
  { name: 'shop box selected', graph: shop, keysOnly: false, moved: [], selection: { kind: 'box', name: 'customers' } },
  { name: 'shop relation selected', graph: shop, keysOnly: false, moved: [], selection: { kind: 'relation', at: 1 } },
  { name: 'twenty fields', graph: twentyFields(), keysOnly: false, moved: [] },
  { name: 'twenty fields keys only', graph: twentyFields(), keysOnly: true, moved: [] },
  { name: 'rich', graph: rich(), keysOnly: false, moved: [], selection: { kind: 'box', name: 'tags' } },
  {
    name: 'rich moved',
    graph: rich(),
    keysOnly: true,
    moved: [{ name: 'tags', left: -123.456, top: 7.005 }],
    selection: { kind: 'relation', at: 3 },
  },
  {
    name: 'empty',
    graph: { database: 'shop', sample: 100, collections: [], relations: [] },
    keysOnly: false,
    moved: [],
  },
];

function placed(each: DrawingCase): readonly Box[] {
  return layout(each.graph, each.keysOnly).boxes.map((box) => {
    const to = each.moved.find((moved) => moved.name === box.name);
    return to === undefined ? box : { ...box, left: to.left, top: to.top };
  });
}

const drawings = drawingCases.map((each) => ({
  ...each,
  drawing: drawing(each.graph, {
    keysOnly: each.keysOnly,
    moved: each.moved,
    ...(each.selection === undefined ? {} : { selection: each.selection }),
  }),
}));

const svgs = drawingCases.map((each) => {
  const boxes = placed(each);
  return {
    name: each.name,
    graph: each.graph,
    boxes,
    keysOnly: each.keysOnly,
    svg: diagramSvg(each.graph, boxes, each.keysOnly),
  };
});

/** A database read from its samples, as `relation.read` reads it: collections, candidates, lookups, references. */
function readDatabase(): Json {
  const listed = [
    { name: 'customers', view: false },
    { name: 'orders', view: false },
    { name: 'products', view: false },
    { name: 'recent', view: true, viewOn: 'orders' },
    { name: 'secrets', view: false },
  ] as const;
  const customers = Array.from({ length: 5 }, (_, at) => ({
    _id: oid(`c${String(at)}`),
    email: `u${String(at)}@x.io`,
  }));
  const products = [{ _id: 'P-1' }, { _id: 'P-2' }, { _id: int(3) }];
  const orders = Array.from({ length: 6 }, (_, at) => ({
    _id: oid(`o${String(at)}`),
    customerId: oid(`c${String(at % 3)}`),
    customerEmail: `u${String(at)}@x.io`,
    items: [{ productId: at % 2 === 0 ? 'P-1' : 'P-2' }, { productId: long('3') }],
    owner: { $ref: 'customers', $id: oid(`c${String(at)}`) },
  }));
  const readings: Record<string, Json> = {
    customers: { documents: 5, unique: ['email'], sample: { documents: customers } },
    orders: { documents: 6, unique: [], sample: { documents: orders } },
    products: { unique: [], sample: { documents: products } },
    secrets: { unique: [], sample: { unreadable: 'not authorized on shop to execute command' } },
  };
  const collections: SampledCollection[] = listed.map((each) =>
    sampledCollection(each, readings[each.name] as Parameters<typeof sampledCollection>[1]),
  );
  const candidates = candidatesOf(collections);
  const lookups = lookupsOf(candidates);
  const found: FoundValues[] = [
    { collection: 'customers', field: '_id', values: [oid('c0'), oid('c1'), oid('c2')] },
    { collection: 'customers', field: 'email', values: orders.slice(0, 5).map((each) => each.customerEmail) },
    { collection: 'products', field: '_id', values: ['P-1', 'P-2', { $numberInt: '3' }] },
  ];
  const graph = referenceGraph({ name: 'shop', sample: 100 }, collections, found);
  return {
    listed,
    readings,
    collections,
    candidates,
    lookups,
    found,
    graph,
    texts: graph.relations.map(relationText),
    noCollections: relations({ database: 'shop', collections: [] }, candidates, found),
  } as unknown as Json;
}

mkdirSync(out, { recursive: true });
const fixture = {
  fields: { documents: mixed, fields: fields(mixed) },
  read: readDatabase(),
  drawings,
  svgs,
};
writeFileSync(`${out}/diagram.json`, `${JSON.stringify(fixture, null, 2)}\n`);
