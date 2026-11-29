/**
 * Feature: nav.pin
 *
 * Pins, unpins and reorders the collections, namespaces, keys, pages and saved queries used most, at the top of the
 * tree island, for each connection. Pins are Datardo's own data (`pins.json`): nothing is read from a deployment.
 */
import type { Pin } from '../../shared/state/nav';
import { type TabShows } from './types';

/** The pin of what a tab shows, when it can be pinned: a database, a document, a console, a playground cannot. */
export function pinOfTab(tab: TabShows): Pin | undefined {
  switch (tab.kind) {
    case 'collection':
      return {
        kind: 'collection',
        database: tab.database,
        collection: tab.collection,
        ...(tab.view === true ? { view: true } : {}),
      };
    case 'keys':
      return tab.namespace === undefined
        ? undefined
        : { kind: 'namespace', database: tab.database, namespace: tab.namespace };
    case 'key':
      return { kind: 'key', database: tab.database, keyHex: hexOfText(tab.key) };
    case 'page':
      return {
        kind: 'page',
        page: tab.page,
        title: tab.title,
        ...(tab.database === undefined ? {} : { database: tab.database }),
      };
    case 'app':
    case 'document':
    case 'playground':
    case 'console':
      return undefined;
  }
}

/** The hexadecimal of the UTF-8 bytes of a text, as a pinned key keeps its name. */
export function hexOfText(name: string): string {
  return [...new TextEncoder().encode(name)].map((byte) => byte.toString(16).padStart(2, '0')).join('');
}

/** The text of a key's name from the hexadecimal of its bytes; bytes that are not UTF-8 show as `\xNN`. */
export function textOfHex(hex: string): string {
  const bytes = new Uint8Array((hex.match(/../g) ?? []).map((pair) => Number.parseInt(pair, 16)));
  try {
    return new TextDecoder('utf-8', { fatal: true }).decode(bytes);
  } catch {
    // A name that is not UTF-8 is shown byte by byte, as value.format does for bytes; nothing is lost from the pin.
    return [...bytes].map((byte) => `\\x${byte.toString(16).padStart(2, '0')}`).join('');
  }
}

/** Whether two pins are the same thing. */
export function isSamePin(one: Pin, other: Pin): boolean {
  return pinKey(one) === pinKey(other);
}

function pinKey(pin: Pin): string {
  switch (pin.kind) {
    case 'collection':
      return `collection ${pin.database}.${pin.collection}`;
    case 'namespace':
      return `namespace ${String(pin.database)} ${pin.namespace}`;
    case 'key':
      return `key ${String(pin.database)} ${pin.keyHex}`;
    case 'page':
      return `page ${pin.database ?? ''} ${pin.page}`;
    case 'saved-query':
      // One in the folder is its file, which another file of the same name is not; one for me is its name.
      return pin.place === 'folder' && pin.file !== undefined
        ? `saved-query file ${pin.file}`
        : `saved-query ${pin.database}.${pin.collection} ${pin.name}`;
  }
}
