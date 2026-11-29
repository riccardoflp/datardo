/**
 * What the features of the tab area share: the name of a connection and whether it is saved, the tab of an
 * identifier, and what a tab shows read back from JSON (from the bridge or from `session.json`).
 */
import { connectionId, type ConnectionId, type TabId } from '../../shared/ids';
import type { AppState } from '../../shared/state';
import type { Tab, TabShows, TabsState } from '../../shared/state/tabs';

/** The name of a saved connection, or its identifier while the connections are not read. */
export function connectionName(state: AppState, connection: ConnectionId): string {
  return state.connections.saved.find((saved) => saved.id === connection)?.name ?? connection;
}

/** Whether a connection is saved. */
export function isSaved(state: AppState, connection: ConnectionId): boolean {
  return state.connections.saved.some((saved) => saved.id === connection);
}

/** A tab by its identifier. */
export function findTab(tabs: TabsState, id: TabId | undefined): Tab | undefined {
  return id === undefined ? undefined : tabs.tabs.find((tab) => tab.id === id);
}

function isObject(value: unknown): value is Readonly<Record<string, unknown>> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function isText(value: unknown): value is string {
  return typeof value === 'string';
}

function isWhole(value: unknown): value is number {
  return typeof value === 'number' && Number.isInteger(value) && value >= 0;
}

/** The fields of an object that are text, among those named. */
function texts<K extends string>(
  object: Readonly<Record<string, unknown>>,
  names: readonly K[],
): Partial<Record<K, string>> {
  return Object.fromEntries(names.flatMap((name) => (isText(object[name]) ? [[name, object[name]]] : []))) as Partial<
    Record<K, string>
  >;
}

function readConnectionShows(
  object: Readonly<Record<string, unknown>>,
  connection: ConnectionId,
): TabShows | undefined {
  const { database } = object;
  switch (object['kind']) {
    case 'collection':
      return isText(database) && isText(object['collection'])
        ? {
            kind: 'collection',
            connection,
            database,
            collection: object['collection'],
            ...(object['view'] === true ? { view: true } : {}),
          }
        : undefined;
    case 'document':
      return isText(database) && isText(object['collection']) && isText(object['id'])
        ? {
            kind: 'document',
            connection,
            database,
            collection: object['collection'],
            id: object['id'],
            ...texts(object, ['idJson']),
            ...(isWhole(object['newDocument']) ? { newDocument: object['newDocument'] } : {}),
            ...(object['view'] === true ? { view: true } : {}),
          }
        : undefined;
    case 'keys':
      return isWhole(database) && isText(object['separator'])
        ? { kind: 'keys', connection, database, separator: object['separator'], ...texts(object, ['namespace']) }
        : undefined;
    case 'key':
      return isWhole(database) && isText(object['key']) && isText(object['separator'])
        ? {
            kind: 'key',
            connection,
            database,
            key: object['key'],
            separator: object['separator'],
            ...texts(object, ['keyHex']),
          }
        : undefined;
    default:
      return readOtherShows(object, connection);
  }
}

function readOtherShows(object: Readonly<Record<string, unknown>>, connection: ConnectionId): TabShows | undefined {
  switch (object['kind']) {
    case 'page': {
      const of = object['of'];
      const sides = Array.isArray(of) && of.every(isText) ? { of: of as readonly string[] } : {};
      return isText(object['page']) && isText(object['title'])
        ? {
            kind: 'page',
            connection,
            page: object['page'],
            title: object['title'],
            ...texts(object, ['database']),
            ...sides,
          }
        : undefined;
    }
    case 'playground':
      return isText(object['title'])
        ? { kind: 'playground', connection, title: object['title'], ...texts(object, ['file']) }
        : undefined;
    case 'console':
      return { kind: 'console', connection };
    default:
      return undefined;
  }
}

/** What a tab shows, read from JSON; `undefined` when it is not one. Fields that are not part of it are left out. */
export function readTabShows(value: unknown): TabShows | undefined {
  if (!isObject(value)) {
    return undefined;
  }
  if (value['kind'] === 'app') {
    const engine = value['engine'];
    return isText(value['page'])
      ? {
          kind: 'app',
          page: value['page'],
          ...(isText(value['edits']) ? { edits: connectionId(value['edits']) } : {}),
          ...(engine === 'mongodb' || engine === 'redis' ? { engine } : {}),
          ...(isText(value['folder']) ? { folder: value['folder'] } : {}),
        }
      : undefined;
  }
  return isText(value['connection']) ? readConnectionShows(value, connectionId(value['connection'])) : undefined;
}
