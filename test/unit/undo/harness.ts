/**
 * What the unit tests of the undo history start from: the system's time zone set to Europe/Rome (the cards' examples
 * are in it), the saved connections Local (MongoDB) and Cache local (Redis), operations of the undo history, and the
 * app's state that holds them.
 */
import { afterAll } from 'vitest';
import type { ConnectionView } from '../../../src/shared/connection';
import { noSecretsSaved } from '../../../src/shared/connection';
import type { Answers, Context, Outcome, Step } from '../../../src/shared/feature';
import { connectionId, featureId } from '../../../src/shared/ids';
import { initialState, type AppState } from '../../../src/shared/state';
import { initialConnectionsState } from '../../../src/shared/state/connections';
import type { Target } from '../../../src/shared/target';
import type { UndoState } from '../../../src/features/undo/state/history';
import { initialUndoState } from '../../../src/features/undo/state/history';
import type { UndoEntry } from '../../../src/features/undo/types';
import { operationId } from '../../../src/features/undo/types';

const zone = process.env['TZ'];
process.env['TZ'] = 'Europe/Rome';
afterAll(() => {
  if (zone === undefined) {
    delete process.env['TZ'];
  } else {
    process.env['TZ'] = zone;
  }
});

/** A local time in Europe/Rome: year, month from 1, day, then hours, minutes and seconds when given. */
export function at(...parts: readonly number[]): number {
  const [year = 2026, month = 1, day = 1, hours = 0, minutes = 0, seconds = 0] = parts;
  return new Date(year, month - 1, day, hours, minutes, seconds).getTime();
}

/** A saved connection. */
export function connection(id: string, name: string, more: Partial<ConnectionView> = {}): ConnectionView {
  return {
    id: connectionId(id),
    name,
    engine: 'mongodb',
    hosts: 'db1:27017',
    readOnly: false,
    keepsUndo: true,
    secrets: { ...noSecretsSaved, connectionString: true },
    ...more,
  };
}

export const localConnection = connection('c-local', 'Local');
export const cacheConnection = connection('c-cache', 'Cache local', { engine: 'redis', hosts: 'cache:6379' });

/** An operation of the undo history on `shop.orders` of Local, recorded at noon on 19 November 2026. */
export function entry(overrides: Partial<UndoEntry> = {}): UndoEntry {
  return {
    id: operationId('op-1'),
    time: at(2026, 11, 19, 12),
    connection: localConnection.id,
    connectionName: 'Local',
    title: 'Update many in shop.orders',
    inserted: 0,
    updated: 3,
    deleted: 0,
    size: 2048,
    engine: 'mongodb',
    database: 'shop',
    collection: 'orders',
    ...overrides,
  } as UndoEntry;
}

/** An operation on the keys of `db0` of Cache local. */
export function keyEntry(overrides: Partial<UndoEntry> = {}): UndoEntry {
  return {
    id: operationId('op-k'),
    time: at(2026, 11, 19, 12),
    connection: cacheConnection.id,
    connectionName: 'Cache local',
    title: 'Delete the key orders:42',
    inserted: 0,
    updated: 0,
    deleted: 1,
    size: 512,
    engine: 'redis',
    database: 0,
    ...overrides,
  } as UndoEntry;
}

/** The undo part of the state with these operations, newest first. */
export function undoWith(entries: readonly UndoEntry[], more: Partial<UndoState> = {}): UndoState {
  return { ...initialUndoState, entries, ...more };
}

/** The app's state with the undo part, other parts given, and the saved connections. */
export function appStateWith(
  undo: UndoState = initialUndoState,
  connections: readonly ConnectionView[] = [localConnection, cacheConnection],
  more: Readonly<Record<string, unknown>> = {},
): AppState {
  return {
    ...initialState,
    connections: { ...initialConnectionsState, loaded: true, saved: connections },
    undo,
    ...more,
  };
}

/** A context of the feature at `now`. */
export function contextOf(
  feature: string,
  state: AppState,
  now: number = at(2026, 11, 19, 14),
  target: Target = { kind: 'app' },
): Context {
  return { feature: featureId(feature), now, platform: 'windows', startedBy: 'user', target, state };
}

/** The steps of a plan, or none when the outcome is not a plan. */
export function stepsOf(outcome: Outcome): readonly Step[] {
  return outcome.kind === 'run' ? outcome.plan.steps : [];
}

/** Answers with these arguments. */
export function withArgs(args: unknown, more: Answers = {}): Answers {
  return { args, ...more };
}
