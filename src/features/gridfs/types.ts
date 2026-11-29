/**
 * What the window shares in the GridFS area: the bucket a feature acts on (`BucketRef`, the glossary's), written
 * `Local › shop › fs`; a file as `gridfs.list` returns it; and the controls of the page and the inspector.
 *
 * A feature of this area is started with `args.connection`, `args.database` and `args.bucket` (the tree, the page and
 * the inspector give them), and `args.id`, the `_id` of the file as canonical Extended JSON, for a feature that acts
 * on one file. Values cross as canonical Extended JSON (R5.5).
 */
import type { Json } from '../../shared/engine-request';
import { type ConnectionId } from '../../shared/ids';
import { type Target } from '../../shared/target';
import { formattedValue } from '../aggregate/mongosh/format';

/** A JSON object, as a reader of arguments and replies sees it. */
export type JsonRecord = Readonly<Record<string, Json>>;

/** Whether a value is a JSON object (not an array, not null). */
export function isRecord(value: unknown): value is JsonRecord {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

/** A bucket: the connection, the database and the name before `.files` and `.chunks`. */
export interface BucketRef {
  readonly connection: ConnectionId;
  readonly database: string;
  readonly bucket: string;
}

/** Where a feature of this area acts: a bucket, with how its connection is now (D14). */
export interface BucketPlace extends BucketRef {
  /** The name of the connection, or its identifier when it is no longer saved. */
  readonly connectionName: string;
  readonly readOnly: boolean;
}

/** The arguments a bucket is named by, as the features of this area are started and read with. */
export function bucketArgs(place: BucketRef): JsonRecord {
  return { connection: place.connection, database: place.database, bucket: place.bucket };
}

/** The target of a bucket: its database. */
export function bucketTarget(place: BucketRef): Target {
  return { kind: 'database', connection: place.connection, database: place.database };
}

/** A file of a bucket, as `gridfs.list` returns it. */
export interface GridFile {
  /** The `_id`, as canonical Extended JSON, with its type. */
  readonly id: Json;
  /** The `_id` in mongosh syntax: `ObjectId("65f1c0ffee0000000000a2c1")`, `"readme"`, `7`. */
  readonly idText: string;
  /** `filename`; empty when missing. */
  readonly filename: string;
  /** `length`, in bytes. */
  readonly length: number;
  readonly chunkSize: number;
  /** `uploadDate`, in milliseconds since 1970; `undefined` when it is not a date. */
  readonly uploadDate?: number;
  /** `metadata.contentType` when it is a text, else the `contentType` at the top, which older drivers wrote. */
  readonly contentType?: string;
  /** `metadata`, when there is one. */
  readonly metadata?: Json;
  /** The files document as the server returned it (`FilesDocument`). */
  readonly document: JsonRecord;
}

/** A value in mongosh syntax on one line (`query.format`). */
export function oneLine(value: Json): string {
  return formattedValue(value, { kind: 'one-line' });
}

/** A control of the page or the inspector: a feature it starts, or a text it copies. */
export type GridControl =
  | {
      readonly kind: 'start';
      readonly label: string;
      readonly tooltip?: string;
      /** The control's identifier, written whole, as `data-feature` carries it. */
      readonly element: string;
      readonly feature: string;
      readonly target: Target;
      readonly args: Json;
    }
  | { readonly kind: 'copy'; readonly label: string; readonly text: string };

/** A control that starts a feature on the bucket, with more arguments (the `_id` of a file). */
export function startControl(
  label: string,
  ids: { readonly element: string; readonly feature: string; readonly tooltip?: string },
  place: BucketRef,
  args: JsonRecord = {},
): GridControl {
  return {
    kind: 'start',
    label,
    ...(ids.tooltip === undefined ? {} : { tooltip: ids.tooltip }),
    element: ids.element,
    feature: ids.feature,
    target: bucketTarget(place),
    args: { ...bucketArgs(place), ...args },
  };
}

/** The arguments of a feature started on one file: its `_id` with its type, and its name. */
export function fileArgs(file: GridFile): JsonRecord {
  return { id: file.id, filename: file.filename };
}
