/**
 * What the tests of the user area start from: the database `shop` of Local (or of the read-only Production), and a
 * context on it.
 */
import type { ConnectionView } from '../../../src/shared/connection';
import type { Json } from '../../../src/shared/engine-request';
import type { Context } from '../../../src/shared/feature';
import { featureId } from '../../../src/shared/ids';
import type { Target } from '../../../src/shared/target';
import { mongoConnection, stateWith } from '../connection/context';

/** Local, a MongoDB connection that writes. */
export const local = mongoConnection();

/** Production, a read-only MongoDB connection. */
export const production = mongoConnection({ name: 'Production', readOnly: true });

/** A context of the feature on a database of the connection (`shop` unless named), at a fixed time. */
export function contextOn(feature: string, connection: ConnectionView = local, database = 'shop'): Context {
  const target: Target = { kind: 'database', connection: connection.id, database };
  return {
    feature: featureId(feature),
    now: Date.UTC(2026, 10, 18, 9),
    platform: 'windows',
    startedBy: 'user',
    target,
    state: stateWith([connection]),
  };
}

/** The arguments of a feature started on a user or a role of `shop` of Local. */
export function onShop(more: Readonly<Record<string, Json>> = {}): Readonly<Record<string, Json>> {
  return { connection: local.id, database: 'shop', ...more };
}
