/**
 * Feature: nav.open-on-another-connection
 *
 * Opens what the active tab shows, with the same query, on another connection of the same engine: the same collection
 * on staging and on production, the same keys on two caches. It reads only, on both sides.
 */
import { text } from './text';
import { findConnection, tabConnection, type ActiveTab, type NavInput, type SavedConnection } from './types';

/** The tabs it is shown on: a collection tab, a keys tab, a key tab. */
export function isShownOn(tab: ActiveTab): boolean {
  return tab.kind === 'collection' || tab.kind === 'keys' || tab.kind === 'key';
}

/** The other saved connections of the engine of the active tab, never the tab's own. */
export function otherConnections(input: NavInput): readonly SavedConnection[] {
  const own = findConnection(input.connections, tabConnection(input.activeTab));
  if (own === undefined || !isShownOn(input.activeTab)) {
    return [];
  }
  return input.connections.filter((connection) => connection.engine === own.engine && connection.id !== own.id);
}

/** Why the button is disabled, or `undefined` when another connection can be chosen. */
export function disabledReason(input: NavInput): string | undefined {
  const own = findConnection(input.connections, tabConnection(input.activeTab));
  if (own === undefined || otherConnections(input).length > 0) {
    return undefined;
  }
  return text.another.noOther(text.engines[own.engine]);
}
