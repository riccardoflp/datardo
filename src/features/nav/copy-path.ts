/**
 * Feature: nav.copy-path
 *
 * Copies the name of what the active tab shows, as the engine writes it, never naming the connection: `shop.orders`,
 * `orders:2026:*`, `orders:2026:42`, `Monitor`.
 */
import { pathSegments } from './path';
import { type TabShows } from './types';

/** The text Copy path copies for what a tab shows, or `undefined` for a tab of the app, which has none. */
export function copiedText(tab: TabShows): string | undefined {
  switch (tab.kind) {
    case 'app':
      return undefined;
    case 'collection':
    case 'document':
      return `${tab.database}.${tab.collection}`;
    case 'keys':
      return tab.namespace === undefined ? `db${String(tab.database)}` : `${tab.namespace}*`;
    case 'key':
      return tab.key;
    case 'page':
    case 'playground':
    case 'console':
      return pathSegments(tab, [])
        .slice(1)
        .map((segment) => segment.label)
        .join(' / ');
  }
}

/** Whether Copy path is offered: the active tab belongs to a connection. */
export function isOffered(tab: TabShows): boolean {
  return copiedText(tab) !== undefined;
}
