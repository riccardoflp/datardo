/**
 * What the tests of the GridFS area draw their pages from: the bucket `fs` of `shop` on Local, the time of the tests,
 * and the file `logo.png` as `gridfs.list` gives it.
 */
import { oneLine, type BucketPlace, type GridFile, type JsonRecord } from '../../../src/features/gridfs/types';
import type { Json } from '../../../src/shared/engine-request';
import { mongoConnection } from '../connection/context';

/** Local, a MongoDB connection that writes. */
export const local = mongoConnection();

/** 2026-11-18 13:02:11 UTC, the time of the tests. */
export const now = Date.UTC(2026, 10, 18, 13, 2, 11);

/** The bucket `fs` of `shop` on Local, as the features see it. */
export const fs: BucketPlace = {
  connection: local.id,
  connectionName: 'Local',
  readOnly: false,
  database: 'shop',
  bucket: 'fs',
};

/** The `_id` of `logo.png`. */
export const logoId: Json = { $oid: '65f1c0ffee0000000000a2c1' };

/** A files document, as the driver writes one. */
export function filesDocument(more: JsonRecord = {}): JsonRecord {
  return {
    _id: logoId,
    length: { $numberLong: '734003' },
    chunkSize: { $numberInt: '261120' },
    uploadDate: { $date: { $numberLong: String(now) } },
    filename: 'logo.png',
    metadata: { contentType: 'image/png' },
    ...more,
  };
}

/** A number of a files document, written as Extended JSON or as a number. */
function numberIn(value: Json | undefined): number {
  if (typeof value === 'number') {
    return value;
  }
  const record = value as Readonly<Record<string, string>> | null | undefined;
  return Number(record?.['$numberLong'] ?? record?.['$numberInt'] ?? record?.['$numberDouble'] ?? 0);
}

/** A file, as `gridfs.list` returns it: the type of `metadata.contentType`, else the one at the top. */
export function gridFile(more: JsonRecord = {}): GridFile {
  const document = filesDocument(more);
  const metadata = document['metadata'];
  const declared = (metadata as JsonRecord | undefined)?.['contentType'] ?? document['contentType'];
  const date = (document['uploadDate'] as { $date?: { $numberLong?: string } } | undefined)?.$date?.$numberLong;
  return {
    id: document['_id'] ?? null,
    idText: oneLine(document['_id'] ?? null),
    filename: typeof document['filename'] === 'string' ? document['filename'] : '',
    length: numberIn(document['length']),
    chunkSize: numberIn(document['chunkSize']),
    ...(date === undefined ? {} : { uploadDate: Number(date) }),
    ...(typeof declared === 'string' ? { contentType: declared } : {}),
    ...(metadata === undefined ? {} : { metadata }),
    document,
  };
}
