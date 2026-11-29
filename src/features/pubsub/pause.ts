/**
 * Feature: pubsub.pause
 *
 * Holds the new messages without unsubscribing, so that the list stands still while it is read. Nothing is sent to
 * the server: the subscriptions stay. **Pause** reads **Resume (42)** while paused, with the number of messages held,
 * as in Mongoster's Watch tab (`src/webview/watch.ts`). The pause is not kept with the tab.
 */
import { text } from './text';
import type { PubSubPage } from './types';

/** What the button of the toolbar reads: **Pause**, **Resume (3)**, or **Resume** when nothing is held. */
export function pauseLabel(page: PubSubPage): string {
  if (!page.kept.paused) {
    return text.pause.pause;
  }
  const held = page.kept.held.length;
  return held === 0 ? text.pause.resume : text.pause.resumeHeld(held);
}

/** Whether **Pause** is offered: the page has a subscription, or is paused. */
export function isPauseOffered(page: PubSubPage): boolean {
  return page.subscriptions.length > 0 || page.kept.paused;
}
