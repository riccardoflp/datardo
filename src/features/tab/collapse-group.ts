/**
 * Feature: tab.collapse-group
 *
 * Puts away the tabs of a connection that is not being worked on, without closing them: a click on the label of a
 * group (`args.connection`), its context menu, or Go to for the group of the active tab. `args.collapsed` says which
 * way; without it the group changes to the other. The app's group cannot be collapsed.
 */
import { type ConnectionId } from '../../shared/ids';
import type { AppState } from '../../shared/state';

/** Whether a group is collapsed. */
export function isCollapsed(state: AppState, connection: ConnectionId): boolean {
  return state.tabs.collapsed.includes(connection);
}
