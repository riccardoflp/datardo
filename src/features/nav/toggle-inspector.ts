/**
 * Feature: nav.toggle-inspector
 *
 * Shows or hides the inspector island, giving the page its room, and back; and chooses which of its two views it
 * shows, the selection or the formatting rules. Offered only while the page of the active tab has something to
 * inspect; the views, on a page that offers Formatting. The choices are one for every tab, and are remembered.
 */
import type { InspectorView } from '../../shared/state/nav';
import { hasSomethingToInspect, offersFormatting, shownView } from './inspector';
import { type NavInput } from './types';

/** Whether **Show inspector** or **Hide inspector** is offered: only while the page has something to inspect. */
export function isOffered(input: NavInput): boolean {
  return hasSomethingToInspect(input.activeTab);
}

/**
 * Whether a view's command is offered: **Formatting rules** on a page that offers Formatting; **Inspect the
 * selection** there while the Formatting view is shown.
 */
export function isViewOffered(input: NavInput, view: InspectorView): boolean {
  if (!offersFormatting(input.activeTab)) {
    return false;
  }
  return view === 'formatting' || (!input.nav.inspectorHidden && shownView(input) === 'formatting');
}
