/**
 * Feature: nav.switch-connection
 *
 * The connection switcher lists every saved connection by folder; choosing one makes it the current connection, makes
 * its last active tab active or opens its Overview, and connects it when it is not connected, without waiting.
 */
import { currentOf } from './current-connection';
import { text } from './text';
import { type ConnectionStatus, type NavInput, type SavedConnection } from './types';

/** How the dot of a connection is drawn, from its state. */
export type Dot = 'filled' | 'ring' | 'turning' | 'turning-warning' | 'error';

/** The dot of a connection in a given state. */
export function dotOf(status: ConnectionStatus): Dot {
  switch (status.kind) {
    case 'connected':
      return 'filled';
    case 'not-connected':
      return 'ring';
    case 'connecting':
      return 'turning';
    case 'reconnecting':
      return 'turning-warning';
    case 'failed':
      return 'error';
  }
}

/** A row of the switcher. */
export interface SwitcherRow {
  readonly connection: SavedConnection;
  readonly engine: string;
  readonly dot: Dot;
  readonly current: boolean;
}

/** A group of rows: the connections in no folder have no heading. */
export interface SwitcherGroup {
  readonly folder?: string;
  readonly rows: readonly SwitcherRow[];
}

/** The switcher with a filter typed: its groups, or the line that says why it lists nothing. */
export interface SwitcherView {
  readonly placeholder: string;
  readonly groups: readonly SwitcherGroup[];
  readonly empty?: string;
  readonly add: { readonly label: string; readonly element: 'connection.add@connection-switcher' };
}

function matches(connection: SavedConnection, filter: string): boolean {
  const typed = filter.trim().toLowerCase();
  const words = [connection.name, connection.folder ?? '', text.engines[connection.engine]];
  return typed === '' || words.some((word) => word.toLowerCase().includes(typed));
}

/** The connections by folder: those in no folder first, then the folders by name, each in the order saved. */
export function switcherGroups(
  connections: readonly SavedConnection[],
  current: SavedConnection | undefined,
  filter: string,
): readonly SwitcherGroup[] {
  const row = (connection: SavedConnection): SwitcherRow => ({
    connection,
    engine: text.engines[connection.engine],
    dot: dotOf(connection.status),
    current: connection.id === current?.id,
  });
  const kept = connections.filter((connection) => matches(connection, filter));
  const loose = kept.filter((connection) => connection.folder === undefined);
  const folders = [...new Set(kept.flatMap((connection) => connection.folder ?? []))].sort((one, other) =>
    one.localeCompare(other),
  );
  const groups: SwitcherGroup[] = loose.length === 0 ? [] : [{ rows: loose.map(row) }];
  for (const folder of folders) {
    groups.push({ folder, rows: kept.filter((connection) => connection.folder === folder).map(row) });
  }
  return groups;
}

/** The connection switcher, with the filter typed. */
export function switcherView(input: NavInput, filter: string): SwitcherView {
  const groups = switcherGroups(input.connections, currentOf(input), filter);
  const add = { label: text.connection.addConnection, element: 'connection.add@connection-switcher' } as const;
  const base = { placeholder: text.switcher.filter, groups, add };
  if (input.connections.length === 0) {
    return { ...base, empty: text.switcher.none };
  }
  return groups.length === 0 ? { ...base, empty: text.switcher.noMatch(filter) } : base;
}
