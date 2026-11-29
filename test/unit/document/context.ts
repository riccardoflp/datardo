/**
 * What the tests of the document area build their values from: the connection Local, and BSON values as canonical
 * Extended JSON.
 */
import type { Json } from '../../../src/shared/engine-request';
import { mongoConnection } from '../connection/context';

/** Local, a MongoDB connection that writes and keeps its undo history. */
export const local = mongoConnection();

/** `Int32` as canonical Extended JSON. */
export function int(value: number): Json {
  return { $numberInt: String(value) };
}

/** `Double` as canonical Extended JSON. */
export function double(text: string): Json {
  return { $numberDouble: text };
}

/** `Int64` as canonical Extended JSON. */
export function long(text: string): Json {
  return { $numberLong: text };
}

/** An `ObjectId` as canonical Extended JSON. */
export function objectId(hex: string): Json {
  return { $oid: hex };
}
