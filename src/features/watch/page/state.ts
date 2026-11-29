/**
 * The state of the Watch changes pages, one for each tab: what is watched, the stream, the change events kept and
 * held, the resume token, and what the tab remembers. It is the part `watch` of the app's state
 * (`src/shared/state/watch.ts`), changed by its reducer from the stream (`watch.stream`) and from the app steps of
 * `watch.pause`, `watch.stop`, `watch.clear` and `watch.visible-events`.
 */

export { endPause, newPage, reduceWatchPages, type WatchPage, type WatchPages } from '../../../shared/state/watch';
