/**
 * Feature: tab.close
 *
 * Closes one tab: `args.tab`, or the active tab. A tab with unsaved changes asks first whether to save them (D33).
 * The tab is remembered for **Reopen closed tab**, and the tab that was active before it becomes active.
 */
import type { AppState } from '../../shared/state';
import type { Tab } from '../../shared/state/tabs';

/** Whether a tab can be closed: always, except Home while it is the only tab. */
export function isOffered(state: AppState, tab: Tab): boolean {
  const alone = state.tabs.tabs.length === 1;
  return !(alone && tab.shows.kind === 'app' && tab.shows.page === 'home');
}
