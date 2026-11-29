/**
 * What the cards of the compare area share: the two sides of a comparison (a collection of a connection each), the
 * options the page shows, what a comparison found, and the bounds of the cards. Values are canonical Extended JSON
 * (R5.5): an `_id` is `{ "$oid": "…" }`, `{ "$numberInt": "7" }`.
 */
import type { Json } from '../../shared/engine-request';
import type { ConnectionId } from '../../shared/ids';
import { savedConnection, type ConnectionsState } from '../../shared/state/connections';
import type { Target } from '../../shared/target';

/** A side of the comparison. */
export type Side = 'left' | 'right';

/** The kind of a difference: on both sides and different, or on one side only. */
export type DifferenceKind = 'different' | 'only-left' | 'only-right';

/** A collection (or view) of a saved connection, one side of a comparison. */
export interface SideRef {
  readonly connection: ConnectionId;
  readonly database: string;
  readonly collection: string;
  readonly view: boolean;
}

/** A side as the page and the confirmations show it, with whether its documents can be changed and why not. */
export interface SideInfo extends SideRef {
  readonly connectionName: string;
  /** Why its documents can't be changed: *The connection Production is read-only.*, *recent is a view.* */
  readonly readOnlyWhy?: 'read-only' | 'view';
}

/** The options as the page shows them: the filter and **Ignore** as typed, the two check boxes. */
export interface ComparisonOptions {
  readonly filter: string;
  readonly ignore: string;
  readonly ignoreOrder: boolean;
  readonly numbersByValue: boolean;
}

/** The four counts of a comparison. */
export interface CompareCounts {
  readonly identical: number;
  readonly different: number;
  readonly onlyLeft: number;
  readonly onlyRight: number;
}

/** One difference: its `_id`, with its BSON type, and its kind. */
export interface Difference {
  readonly id: Json;
  readonly kind: DifferenceKind;
}

/** What `compare.read` found: the counts, and every difference in the order of the card. */
export interface CompareResult {
  readonly counts: CompareCounts;
  readonly differences: readonly Difference[];
  /** Whether the comparison had a filter, which the summary says. */
  readonly filtered: boolean;
}

/** The key of an `_id` that tells two `_id`s apart by type and value: its canonical Extended JSON as text. */
export function idKey(id: Json): string {
  return JSON.stringify(id);
}

/** A side as JSON, for the arguments of a read. */
export function sideJson(side: SideRef): Json {
  return { connection: side.connection, database: side.database, collection: side.collection, view: side.view };
}

/** A side as the page shows it, from the saved connections: its connection's name and why it can't be changed. */
export function sideInfoIn(connections: ConnectionsState, side: SideRef): SideInfo {
  const saved = savedConnection(connections, side.connection);
  const why = saved?.readOnly === true ? 'read-only' : side.view ? 'view' : undefined;
  return {
    ...side,
    connectionName: saved?.name ?? side.connection,
    ...(why === undefined ? {} : { readOnlyWhy: why }),
  };
}

/** The target of the collection of a side. */
export function sideTarget(side: SideRef): Target {
  return { kind: 'collection', connection: side.connection, database: side.database, collection: side.collection };
}
