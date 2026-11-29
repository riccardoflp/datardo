/**
 * Feature: watch.resume
 *
 * Opens the stream right after the last change event the page received, with its resume token, so that what was
 * written while the stream was closed is not lost: `resumeAfter` after **Stop** or an error, `startAfter` after the
 * `invalidate` of a drop or a rename, which the server refuses to resume after. The token is kept with the tab while
 * Datardo runs; **Clear** does not forget it. The core opens it (`core/features/src/watch/resume.rs`); here, when it
 * is offered.
 */
import { type WatchPage } from './page/state';
import { isOpen } from './stop';

/** Whether **Start from the last change** is offered: the stream is stopped or in error, and gave a resume token. */
export function isOffered(page: WatchPage): boolean {
  return !isOpen(page) && page.resumeToken !== undefined;
}
