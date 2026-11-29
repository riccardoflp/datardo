/**
 * What the unit tests of the Index advisor build their inputs from: indexes and collections as `advisor.read-indexes`
 * returns them, and slow operations as the Monitor page reads them from documents of `system.profile` (the reading of
 * a document runs in the core). The values of Extended JSON are the Monitor page's (`test/unit/monitor/context.ts`).
 */
import type { AdvisorCollection, AdvisorIndex } from '../../../src/features/advisor/types';
import { isRecord, isTypedValue, numberOf } from '../../../src/features/monitor/parts/ejson';
import type { IndexKey, QueryParts, SlowQuery } from '../../../src/features/monitor/types';
import { formattedValue } from '../../../src/features/query/format';
import type { Json } from '../../../src/shared/engine-request';
import { int, long } from '../monitor/context';

/** A day, in milliseconds. */
export const day = 86_400_000;

/** An hour, in milliseconds. */
export const hour = 3_600_000;

/** A megabyte, in bytes. */
export const megabyte = 1024 * 1024;

/** The keys of an index, `{ status: 1, createdAt: -1 }`, in order. */
export function indexKeyOf(key: Readonly<Record<string, number | string>>): IndexKey {
  return Object.entries(key).map(([field, value]) => ({ field, value }));
}

/** An index with its keys (`{ status: 1, createdAt: -1 }`), plain unless `more` says otherwise. */
export function index(
  name: string,
  key: Readonly<Record<string, number | string>>,
  more: Partial<AdvisorIndex> = {},
): AdvisorIndex {
  return { name, key: indexKeyOf(key), unique: false, sparse: false, hidden: false, building: false, ...more };
}

/** `_id_ { _id: 1 }`. */
export const idIndex: AdvisorIndex = index('_id_', { _id: 1 }, { unique: true });

/** A collection of `shop.orders`-like namespace with its indexes. */
export function collectionOf(namespace: string, indexes: readonly AdvisorIndex[]): AdvisorCollection {
  const [database = '', ...rest] = namespace.split('.');
  return { database, collection: rest.join('.'), indexes };
}

/** What a slow operation is made of. */
export interface OperationGiven {
  readonly namespace?: string;
  readonly filter?: Json;
  readonly sort?: Json;
  readonly pipeline?: readonly Json[];
  readonly millis?: number;
  readonly examined?: number;
  readonly returned?: number;
  readonly plan?: string;
  readonly inMemorySort?: boolean;
  /** A `getMore` of the cursor this `find` opened. */
  readonly getMore?: boolean;
  /** When it ran, in milliseconds since 1970. */
  readonly time?: number;
}

function commandOf(collection: string, given: OperationGiven): Json {
  return given.pipeline === undefined
    ? { find: collection, filter: given.filter ?? {}, ...(given.sort === undefined ? {} : { sort: given.sort }) }
    : { aggregate: collection, pipeline: [...given.pipeline], cursor: {} };
}

/** A document of `system.profile` as the server writes it. */
export function profileDocument(given: OperationGiven): Json {
  const namespace = given.namespace ?? 'shop.orders';
  const collection = namespace.slice(namespace.indexOf('.') + 1);
  const command = commandOf(collection, given);
  return {
    op: given.getMore === true ? 'getmore' : given.pipeline === undefined ? 'query' : 'command',
    ns: namespace,
    command: given.getMore === true ? { getMore: long(1), collection } : command,
    ...(given.getMore === true ? { originatingCommand: command } : {}),
    docsExamined: int(given.examined ?? 0),
    nreturned: int(given.returned ?? 0),
    ...(given.inMemorySort === true ? { hasSortStage: true } : {}),
    planSummary: given.plan ?? 'COLLSCAN',
    millis: int(given.millis ?? 200),
    ts: { $date: { $numberLong: String(given.time ?? Date.UTC(2026, 10, 17, 12, 0, 0)) } },
  };
}

/** The parts inside which the numbers of a query are its shape (`monitor.query-shape`, rule 5). */
const keepingParts = new Set(['sort', 'projection', '$sort', '$project']);

/** The shape of a value as the core gives it (`core/features/src/monitor/query_shape.rs`): its literal values `?`. */
function valueShape(value: Json, keep = false): string {
  if (value === null) {
    return '?';
  }
  if (Array.isArray(value)) {
    const items = value as readonly Json[];
    const shapes = [...new Set(items.map((item) => valueShape(item, keep)))];
    return items.length === 0 ? '[]' : shapes.length === 1 && shapes[0] === '?' ? '[?]' : `[${shapes.join(', ')}]`;
  }
  if (isTypedValue(value)) {
    const number = numberOf(value);
    return '$regularExpression' in value ? '/?/' : keep && number !== undefined ? String(number) : '?';
  }
  if (isRecord(value)) {
    const entries = Object.entries(value);
    const key = (name: string): string => (/^[A-Za-z_$][\w$]*$/u.test(name) ? name : JSON.stringify(name));
    const fields = entries.map(([name, item]) => `${key(name)}: ${valueShape(item, keep || keepingParts.has(name))}`);
    return entries.length === 0 ? '{}' : `{ ${fields.join(', ')} }`;
  }
  if (typeof value === 'string') {
    return value.startsWith('$') ? JSON.stringify(value) : '?';
  }
  return keep && (typeof value === 'number' || typeof value === 'boolean') ? String(value) : '?';
}

/** The kind, the query parts and the shape of a `find` or an `aggregate`, as the core reads them from its command. */
function readOf(given: OperationGiven): { readonly kind: string; readonly query: QueryParts; readonly shape: string } {
  if (given.pipeline !== undefined) {
    const pipeline = [...given.pipeline];
    return { kind: 'aggregate', query: { pipeline }, shape: valueShape(pipeline) };
  }
  const filter = given.filter ?? {};
  const query: QueryParts = given.sort === undefined ? { filter } : { filter, sort: given.sort };
  const sort = given.sort === undefined ? '' : ` · sort ${valueShape(given.sort, true)}`;
  return { kind: 'find', query, shape: `${valueShape(filter)}${sort}` };
}

/** A slow operation, as the Monitor page reads it from its document of `system.profile`. */
export function operation(given: OperationGiven): SlowQuery {
  const document = profileDocument(given);
  const namespace = given.namespace ?? 'shop.orders';
  const read = commandOf(namespace.slice(namespace.indexOf('.') + 1), given);
  const getMore = given.getMore === true;
  const { kind, query, shape } = readOf(given);
  // The command on one line leaves out what is not the query (`cursor` of an aggregate).
  const { cursor: _cursor, ...command } = read as Readonly<Record<string, Json>>;
  return {
    source: 'profiler',
    time: given.time ?? Date.UTC(2026, 10, 17, 12, 0, 0),
    namespace,
    kind,
    getMore,
    millis: given.millis ?? 200,
    docsExamined: given.examined ?? 0,
    returned: given.returned ?? 0,
    plan: given.plan ?? 'COLLSCAN',
    inMemorySort: given.inMemorySort === true,
    query,
    shape,
    command: formattedValue(command, 'one-line'),
    record: document,
  };
}

/** The same operation several times. */
export function times(count: number, given: OperationGiven): readonly SlowQuery[] {
  return Array.from({ length: count }, () => operation(given));
}
