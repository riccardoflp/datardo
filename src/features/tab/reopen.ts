/**
 * Feature: tab.reopen
 *
 * Brings back the tab that was just closed, with the section and the query it had, in its group at the place it had.
 * The last 20 tabs closed in this run are offered, the last closed first; one whose target has a tab again is skipped.
 */
import type { AppState } from '../../shared/state';
import type { ClosedTab } from '../../shared/state/tabs';
import { targetKey } from './same-target';
import { isSaved } from './types';

/** The closed tab that would be reopened now: the last closed among the last 20 whose target has no tab. */
export function nextToReopen(state: AppState): ClosedTab | undefined {
  const open = new Set(state.tabs.tabs.map((tab) => targetKey(tab.shows, state.app.platform)));
  return state.tabs.closed.find((closed) => {
    const connection = closed.shows.kind === 'app' ? undefined : closed.shows.connection;
    return closed.reopenable && !open.has(closed.key) && (connection === undefined || isSaved(state, connection));
  });
}

/** Whether a closed tab can be reopened. */
export function isOffered(state: AppState): boolean {
  return nextToReopen(state) !== undefined;
}
