/**
 * What the tests of the relation area build their inputs from: values as canonical Extended JSON, collections with
 * their fields, relations, and the worked examples of the cards.
 */
import type {
  ReferenceGraph,
  ReferenceType,
  Relation,
  RelationKind,
  SampledCollection,
  SampledField,
} from '../../../src/features/relation/types';
import type { Json } from '../../../src/shared/engine-request';

/** An `ObjectId` whose 24 digits end with `end`. */
export function oid(end: string): Json {
  return { $oid: end.padStart(24, '0') };
}

/** `Int64`. */
export function long(value: string): Json {
  return { $numberLong: value };
}

/** A UUID of 16 bytes, from its hexadecimal digits. */
export function uuid(hex: string): Json {
  const bytes = hex.replace(/-/gu, '').match(/../gu) ?? [];
  const base64 = btoa(String.fromCharCode(...bytes.map((pair) => Number.parseInt(pair, 16))));
  return { $binary: { base64, subType: '04' } };
}

/** A field of one document holding `value`, of the type `type`, whose values are of the reference type `kind`. */
function field(path: string, type: string, kind: ReferenceType, value: Json): SampledField {
  return {
    path,
    label: path,
    depth: 0,
    types: [type],
    share: 1,
    several: false,
    values: [{ type: kind, values: [value] }],
    dbrefs: [],
  };
}

/** A collection sampled from one document, whose fields are given with their types, with its unique fields. */
function sampled(
  name: string,
  fields: readonly (readonly [string, string, ReferenceType, Json])[],
  unique: readonly string[] = [],
): SampledCollection {
  return {
    name,
    view: false,
    sampled: 1,
    fields: fields.map(([path, type, kind, value]) => field(path, type, kind, value)),
    unique,
  };
}

/** A collection whose fields are named, one row each, with a sample of one document. */
export function withFields(name: string, paths: readonly string[], unique: readonly string[] = []): SampledCollection {
  const listed: SampledField[] = paths.map((path) => ({
    path,
    label: path,
    depth: path.split('.').length - 1,
    types: [path === '_id' ? 'objectId' : 'string'],
    share: 1,
    several: false,
    values: [],
    dbrefs: [],
  }));
  return { name, view: false, sampled: 1, fields: listed, unique };
}

/** A view of `on`. */
export function view(name: string, on: string): SampledCollection {
  return { name, view: true, viewOn: on, sampled: 0, fields: [], unique: [] };
}

/** A relation, a reference unless said. */
export function relation(
  from: string,
  to: string,
  more: Partial<Relation> & { readonly kind?: RelationKind } = {},
): Relation {
  const [fromCollection = '', ...fieldParts] = from.split('.');
  const [toCollection = '', ...toParts] = to.split('.');
  const field = fieldParts.join('.');
  return {
    from: fromCollection,
    field,
    fieldLabel: field,
    to: toCollection,
    toField: toParts.join('.') || '_id',
    several: false,
    kind: 'reference',
    found: 20,
    lookedUp: 20,
    ...more,
  };
}

/** The database of the worked examples of `relation.layout` and `relation.export-mermaid`, without `audit` and `logs`. */
export const shopGraph: ReferenceGraph = {
  database: 'shop',
  sample: 100,
  collections: [
    sampled(
      'customers',
      [
        ['_id', 'objectId', 'objectId', oid('1')],
        ['name', 'string', 'string', 'Ada'],
        ['email', 'string', 'string', 'ada@example.com'],
      ],
      ['email'],
    ),
    sampled('orders', [
      ['_id', 'objectId', 'objectId', oid('2')],
      ['customerId', 'objectId', 'objectId', oid('1')],
      ['productId', 'string', 'string', 'P-1'],
      ['total', 'double', 'number', { $numberDouble: '12.5' }],
    ]),
    sampled('products', [
      ['_id', 'string', 'string', 'P-1'],
      ['name', 'string', 'string', 'Lamp'],
    ]),
  ],
  relations: [relation('orders.customerId', 'customers._id'), relation('orders.productId', 'products._id')],
};

/** The references of the worked examples of `relation.targets` and `relation.referrers`. */
export const shopReferences: readonly Relation[] = [
  relation('orders.customer', 'users._id'),
  relation('orders.customerEmail', 'users.email'),
  relation('orders.owner', 'users._id'),
  relation('orders.owner', 'admins._id'),
  relation('orders.tagIds', 'tags._id', { several: true }),
  relation('posts.tagIds', 'tags._id', { several: true }),
  relation('posts.author', 'users._id', { kind: 'dbref', found: 0, lookedUp: 0 }),
  relation('recent', 'orders', { kind: 'view', field: '', fieldLabel: '', toField: '' }),
];

/** The ObjectId of the worked examples, `65f1c0a2b3d4e5f6a7b8c9aa`. */
export const ada: Json = { $oid: '65f1c0a2b3d4e5f6a7b8c9aa' };
