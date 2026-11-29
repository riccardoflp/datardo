/**
 * Feature: pubsub.reconnect
 *
 * Opens the page's connection again and subscribes again to every channel and pattern of its list, and marks in the
 * list where messages may be missing: Redis keeps nothing of Pub/Sub, so a message published while the page was
 * disconnected is never received. It starts by itself when the page's connection closes while the page has
 * subscriptions, after 1, 2, 4, 8 and 16 seconds, then every 30 seconds, for as long as the saved connection is
 * connected and the tab is open; **Reconnect now** in the banner tries at once.
 */
import { text } from './text';
import type { Gap, PubSubPage } from './types';
import { clockText } from './types';

/** The banner over the list while disconnected, with the error of the last try under its first line. */
export function bannerOf(page: PubSubPage): readonly string[] | undefined {
  if (page.disconnectedAt === undefined || page.pageConnection === 'open') {
    return undefined;
  }
  const first = text.reconnect.banner(clockText(page.disconnectedAt, page.offsetMinutes));
  return page.retryError === undefined ? [first] : [first, page.retryError];
}

/** The row of a gap in words: *Disconnected from 14:05:09 to 14:05:12: messages published in between…* */
export function gapText(gap: Gap, offsetMinutes: number): string {
  return text.reconnect.gap(clockText(gap.from, offsetMinutes), clockText(gap.to, offsetMinutes));
}

/** The seconds until the next try, as the state counts them down: never below 1. */
export function secondsToRetry(page: PubSubPage, now: number): number | undefined {
  return page.retryAt === undefined ? undefined : Math.max(1, Math.ceil((page.retryAt - now) / 1000));
}
