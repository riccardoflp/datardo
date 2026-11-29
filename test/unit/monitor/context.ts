/**
 * What the unit tests of the Monitor page build their inputs from: the MongoDB connections Local (allows writes),
 * Production (read-only) and Cluster (through a mongos), the app's state with them connected, the time of the tests
 * and the values of canonical Extended JSON.
 */
import type { ConnectionView } from '../../../src/shared/connection';
import type { Json } from '../../../src/shared/engine-request';
import { connectionId } from '../../../src/shared/ids';
import type { AppState } from '../../../src/shared/state';
import { mongoConnection, stateWith } from '../connection/context';

/** Local: a MongoDB connection that allows writes. */
export const local: ConnectionView = mongoConnection();

/** Production: a read-only MongoDB connection. */
export const production: ConnectionView = mongoConnection({
  id: connectionId('c-production'),
  name: 'Production',
  readOnly: true,
});

/** Cluster: a MongoDB connection through a mongos. */
export const cluster: ConnectionView = mongoConnection({ id: connectionId('c-cluster'), name: 'Cluster' });

/** The app's state with the three connections connected, Local current; Cluster reaches a mongos. */
export function monitorState(): AppState {
  const state = stateWith([local, production, cluster], {
    [local.id]: 'connected',
    [production.id]: 'connected',
    [cluster.id]: 'connected',
  });
  const live = {
    ...state.connections.live,
    [local.id]: {
      state: 'connected' as const,
      server: { engine: 'mongodb' as const, version: '8.2.0', topology: { kind: 'standalone' as const }, hosts: [] },
    },
    [cluster.id]: {
      state: 'connected' as const,
      server: { engine: 'mongodb' as const, version: '8.2.0', topology: { kind: 'sharded' as const }, hosts: [] },
    },
  };
  return { ...state, connections: { ...state.connections, live }, nav: { ...state.nav, current: local.id } };
}

/** 14:00:00 on 17 November 2026, UTC: the time of the tests. */
export const now = Date.UTC(2026, 10, 17, 14, 0, 0);

/** An Int32 of canonical Extended JSON. */
export function int(value: number): Json {
  return { $numberInt: String(value) };
}

/** A Long of canonical Extended JSON. */
export function long(value: number): Json {
  return { $numberLong: String(value) };
}

/** A date of canonical Extended JSON. */
export function date(iso: string): Json {
  return { $date: { $numberLong: String(Date.parse(iso)) } };
}
