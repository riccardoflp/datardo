/**
 * Feature: nav.back
 *
 * Back and Forward through the places shown, as a browser does. A place is a tab and the section shown; the list is
 * for one run, keeps the last 100 places, and Back and Forward move in it without adding to it.
 */
import type { NavHistory, NavPlace } from '../../shared/state/nav';
import { findConnection, type NavInput, type SavedConnection } from './types';

/** Which way to go. */
export type HistoryDirection = 'back' | 'forward';

/** Whether a place can still be opened: a place of a connection that was removed cannot. */
export function isReachable(place: NavPlace, connections: readonly SavedConnection[]): boolean {
  return place.connection === undefined || findConnection(connections, place.connection) !== undefined;
}

/** The index of the place Back or Forward goes to, skipping those that cannot be opened; `undefined` when none. */
export function destination(
  history: NavHistory,
  direction: HistoryDirection,
  connections: readonly SavedConnection[],
): number | undefined {
  const step = direction === 'back' ? -1 : 1;
  for (let index = history.index + step; index >= 0 && index < history.places.length; index += step) {
    const place = history.places[index];
    if (place !== undefined && isReachable(place, connections)) {
      return index;
    }
  }
  return undefined;
}

/** Whether Back, or Forward, has a place to go to. */
export function canGo(input: NavInput, direction: HistoryDirection): boolean {
  return destination(input.nav.history, direction, input.connections) !== undefined;
}
