/**
 * Feature: palette.open-result
 *
 * Opens what is selected in Go to's list: the core plans what the feature of the row plans (`tab.activate`, `tab.open`,
 * `nav.switch-connection`, `palette.run-command`, `saved-query.run`). Here, what the window starts it with, and whether
 * Go to stays open: opened in the background (`Ctrl+Enter`, a click with `Ctrl` or with the middle button), a row that
 * opens a tab leaves the active tab active and Go to open.
 */
import type { Json } from '../../shared/engine-request';
import type { OpenTarget } from './types';

/** How a row is opened: `Enter` or a click; or `Ctrl+Enter`, a click with `Ctrl` or with the middle button. */
export type Opening = 'foreground' | 'background';

/** Whether opening a row leaves Go to open: only a row that opens a tab, opened in the background. */
export function staysOpen(opens: OpenTarget, opening: Opening): boolean {
  return opening === 'background' && opens.kind === 'show';
}

/** The arguments to start this feature with, for a row. */
export function openArgs(opens: OpenTarget, opening: Opening): Json {
  return JSON.parse(JSON.stringify({ opens, background: opening === 'background' })) as Json;
}
