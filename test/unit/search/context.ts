/**
 * What the tests of the search area start the features from: the connection Local (and the read-only Production, and
 * a Redis connection), a context on one of them, and values as canonical Extended JSON.
 */
import type { Json } from '../../../src/shared/engine-request';
import type { Context } from '../../../src/shared/feature';
import { connectionId, featureId } from '../../../src/shared/ids';
import type { Target } from '../../../src/shared/target';
import { mongoConnection, redisConnection, stateWith } from '../connection/context';

/** Local, a MongoDB connection whose connection string names the database `app`. */
export const local = mongoConnection();

/** Production, a read-only MongoDB connection. */
export const production = mongoConnection({ id: connectionId('c-prod'), name: 'Production', readOnly: true });

/** A Redis connection, which has no Search documents page. */
export const cache = redisConnection();

/** A context of the feature on a target (the connection Local unless given), at a fixed time. */
export function contextOn(feature: string, target?: Target, startedBy: Context['startedBy'] = 'user'): Context {
  return {
    feature: featureId(feature),
    now: Date.UTC(2026, 10, 19, 9),
    platform: 'windows',
    startedBy,
    target: target ?? { kind: 'connection', connection: local.id },
    state: stateWith([local, production, cache]),
  };
}

/** `Int32` as canonical Extended JSON. */
export function int(value: number): Json {
  return { $numberInt: String(value) };
}
