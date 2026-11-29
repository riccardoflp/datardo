/**
 * What the window shares in the document area: where the documents are (the collection, its connection and how that
 * connection is now), and what the undo history keeps of a write. Values cross as canonical Extended JSON (R5.5): an
 * `_id` is `{ "$oid": "…" }`, `{ "$numberInt": "7" }`.
 */
import type { Json } from '../../shared/engine-request';
import { type ConnectionId, type TabId } from '../../shared/ids';

/** A collection of a saved connection, with how the connection is when the feature is started (D14). */
export interface DocumentPlace {
  readonly connection: ConnectionId;
  /** The name of the connection, or its identifier when it is no longer saved. */
  readonly connectionName: string;
  /** Whether the connection is still saved: a document history page can outlive it (`document.restore-version`). */
  readonly saved: boolean;
  readonly readOnly: boolean;
  /** Whether the connection keeps its undo history (`undo.per-connection`). */
  readonly keepsUndo: boolean;
  readonly database: string;
  readonly collection: string;
  /** Whether the collection is a view. */
  readonly view: boolean;
  /** The tab the feature was started from, when it was a collection tab or a document tab. */
  readonly tab?: TabId;
}

/** A JSON object, as a reader of arguments sees it. */
export type JsonRecord = Readonly<Record<string, Json>>;

/** Whether a value is a JSON object (not an array, not null). */
export function isRecord(value: unknown): value is JsonRecord {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

/** `shop.orders`, as the cards write a namespace. */
export function namespaceText(place: DocumentPlace): string {
  return `${place.database}.${place.collection}`;
}

/**
 * What the undo history keeps before the steps of a write (`undo.record`, "Reads"): the documents matching the filter
 * the steps send, the documents with given `_id`s, or the documents the steps insert, whose `_id`s are those of the
 * replies when the documents have none. `count` is the number the plan announces (`undo.note`).
 */
export type KeptDocuments =
  | {
      readonly kind: 'filter';
      readonly connection: ConnectionId;
      readonly database: string;
      readonly collection: string;
      readonly filter: Json;
      /** The filter as the user wrote it, when the steps send a narrower one (D39). */
      readonly written?: Json;
      readonly count: number;
    }
  | {
      readonly kind: 'ids';
      readonly connection: ConnectionId;
      readonly database: string;
      readonly collection: string;
      readonly ids: readonly Json[];
      readonly count: number;
    }
  | {
      readonly kind: 'inserted';
      readonly connection: ConnectionId;
      readonly database: string;
      readonly collection: string;
      /** The `_id`s of the documents that carry one; the others are taken from the replies of the steps. */
      readonly ids: readonly Json[];
      readonly count: number;
    };

/** The collection of a place, as what the undo history keeps names it. */
export function keptCollection(place: DocumentPlace): {
  readonly connection: ConnectionId;
  readonly database: string;
  readonly collection: string;
} {
  return { connection: place.connection, database: place.database, collection: place.collection };
}
