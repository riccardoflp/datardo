/**
 * The pages of the unit tests of the Watch changes area: a page in each state, the app's state that holds it, and a
 * context of a feature started on its tab.
 */
import { newPage, type WatchPage } from '../../../src/features/watch/page/state';
import type { Watched, WatchEvent } from '../../../src/features/watch/types';
import type { Json } from '../../../src/shared/engine-request';
import type { JsonFields } from '../../../src/shared/state/watch';
import type { Context } from '../../../src/shared/feature';
import { tabId } from '../../../src/shared/ids';
import type { AppState } from '../../../src/shared/state';
import { contextOf } from '../connection/context';
import { local, mongoState } from '../history/recorded';

/** The tab of the page. */
export const tab = tabId('t-watch');

/** The collection shop.orders of Local. */
export const orders: Watched = { connection: local.id, database: 'shop', collection: 'orders' };

/** A page watching `watched`, changed by `overrides`. */
export function pageOf(overrides: Partial<WatchPage> = {}, watched: Watched = orders): WatchPage {
  return { ...newPage(watched), ...overrides };
}

const fieldsOf = (value: Json | undefined): JsonFields | undefined =>
  typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as JsonFields) : undefined;

/**
 * A change event as the core sends it to the window: the parts it takes from `change` as they are, and its time, `_id`
 * and **changes** as `shown` says them (the core writes them: `watch.event-summary`).
 */
export function eventOf(
  change: Json,
  number: number,
  shown: { readonly time?: number; readonly id?: string; readonly changes?: string } = {},
): WatchEvent {
  const event = fieldsOf(change) ?? {};
  const ns = fieldsOf(event['ns']) ?? {};
  const database = typeof ns['db'] === 'string' ? ns['db'] : '';
  const description = fieldsOf(event['updateDescription']);
  const after = fieldsOf(event['fullDocument']);
  const before = fieldsOf(event['fullDocumentBeforeChange']);
  return {
    number,
    time: shown.time ?? 0,
    type: typeof event['operationType'] === 'string' ? event['operationType'] : '',
    namespace: typeof ns['coll'] === 'string' ? `${database}.${ns['coll']}` : database,
    id: shown.id ?? '',
    changes: shown.changes ?? '',
    ...(description === undefined
      ? {}
      : {
          updated: fieldsOf(description['updatedFields']) ?? {},
          removed: (description['removedFields'] as readonly string[] | undefined) ?? [],
          truncated: ((description['truncatedArrays'] as readonly JsonFields[] | undefined) ?? []).map((each) => ({
            field: each['field'] as string,
            size: Number((each['newSize'] as JsonFields)['$numberInt']),
          })),
        }),
    ...(after === undefined ? {} : { after }),
    ...(before === undefined ? {} : { before }),
    ...(event['_id'] === undefined ? {} : { token: event['_id'] }),
    event,
  };
}

/** What the core shows of the change events recorded from a collection that records pre-images (`watch-change-events`). */
export const recordedShown = [
  {
    time: 1_795_051_292_371,
    id: '7',
    changes: '{ _id: 7, status: "new", note: "gift", when: ISODate("2026-11-18T00:00:00.000Z") }',
  },
  { time: 1_795_051_292_377, id: '7', changes: 'set status, total · unset note' },
  { time: 1_795_051_292_379, id: '7', changes: '{ _id: 7, status: "replaced", tags: ["a", "b"] }' },
  { time: 1_795_051_292_382, id: '7', changes: '' },
  { time: 1_795_051_292_386, id: '', changes: '→ history-record.orders_old' },
  { time: 1_795_051_292_386, id: '', changes: '' },
] as const;

/** A change event of the type, numbered. */
export function changeEvent(number: number, type = 'insert', fields: Readonly<Record<string, Json>> = {}): WatchEvent {
  const change = {
    _id: { _data: `token-${String(number)}` },
    operationType: type,
    ns: { db: 'shop', coll: 'orders' },
    documentKey: { _id: { $numberInt: String(number) } },
    wallTime: { $date: { $numberLong: String(1_763_400_000_000 + number) } },
    ...(type === 'insert' ? { fullDocument: { _id: { $numberInt: String(number) }, status: 'new' } } : {}),
    ...fields,
  };
  return eventOf(change, number, {
    time: 1_763_400_000_000 + number,
    id: 'documentKey' in fields ? '' : String(number),
    changes: type === 'insert' ? `{ _id: ${String(number)}, status: "new" }` : '',
  });
}

/** The app's state with the page on its tab. */
export function stateWithPage(page: WatchPage, topology: 'standalone' | 'replica-set' = 'replica-set'): AppState {
  return { ...mongoState(topology), watch: { [tab]: page } };
}

/** A context of a feature started on the page's tab. */
export function onPage(
  feature: string,
  page: WatchPage,
  topology: 'standalone' | 'replica-set' = 'replica-set',
): Context {
  return contextOf(feature, stateWithPage(page, topology), { kind: 'tab', tab });
}
