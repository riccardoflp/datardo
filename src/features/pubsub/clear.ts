/**
 * Feature: pubsub.clear
 *
 * Empties the list of messages, with the messages a pause holds, to start watching from now. Nothing is sent to the
 * server: the subscriptions, the filter and the pause stay. No confirmation, as **Clear** of the Watch changes page;
 * the messages are kept nowhere else, so it cannot be undone.
 */
import type { PubSubPage } from './types';

/** Whether **Clear** is offered: the list or the held messages are not empty. */
export function isClearOffered(page: PubSubPage): boolean {
  return page.kept.listed.length > 0 || page.kept.held.length > 0;
}
