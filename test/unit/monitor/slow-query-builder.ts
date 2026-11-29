/**
 * Slow operations built for the unit tests of the Slow queries section: a `find` on `shop.orders` unless told
 * otherwise, with its shape written as the core's `monitor.query-shape` writes the shape of plain values.
 */
import type { Json } from '../../../src/shared/engine-request';
import type { QueryParts, SlowQuery } from '../../../src/features/monitor/types';
import { now } from './context';

/** The shape of a plain value: `?` for a value, numbers kept inside a sort or a projection. */
function valueShape(value: Json, keep = false): string {
  if (Array.isArray(value)) {
    return value.length === 0
      ? '[]'
      : `[${[...new Set((value as readonly Json[]).map((item) => valueShape(item, keep)))].join(', ')}]`;
  }
  if (value !== null && typeof value === 'object') {
    const fields = Object.entries(value).map(
      ([key, item]) => `${key}: ${valueShape(item, keep || key === '$sort' || key === '$project')}`,
    );
    return fields.length === 0 ? '{}' : `{ ${fields.join(', ')} }`;
  }
  if (typeof value === 'string' && value.startsWith('$')) {
    return JSON.stringify(value);
  }
  return keep && (typeof value === 'number' || typeof value === 'boolean') ? String(value) : '?';
}

function shapeOf(kind: string, query: QueryParts): string {
  if (kind === 'aggregate') {
    return valueShape(query.pipeline ?? []);
  }
  const parts = [
    query.filter === undefined ? '' : valueShape(query.filter),
    query.sort === undefined ? '' : `sort ${valueShape(query.sort, true)}`,
    query.projection === undefined ? '' : `project ${valueShape(query.projection, true)}`,
    query.update === undefined ? '' : `update ${valueShape(query.update)}`,
  ].filter((part) => part !== '');
  return parts.length === 0 ? (kind === 'find' ? '{}' : '') : parts.join(' · ');
}

/** A slow operation: the fields given, the others of a `find` of `{ status: "paid" }` on `shop.orders`. */
export function slowQuery(fields: Partial<SlowQuery> & { readonly query?: QueryParts } = {}): SlowQuery {
  const kind = fields.kind ?? 'find';
  const query = fields.query ?? { filter: { status: 'paid' } };
  return {
    source: 'profiler',
    time: now,
    namespace: 'shop.orders',
    getMore: false,
    millis: 100,
    inMemorySort: false,
    command: `{ ${kind}: "orders" }`,
    record: { op: kind },
    ...fields,
    kind,
    query,
    shape: fields.shape ?? shapeOf(kind, query),
  };
}
