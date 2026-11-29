/**
 * Feature: tree.color-of
 *
 * The rule every surface of a database or a collection follows: the collection's own color, otherwise its database's
 * own, otherwise its connection's; an own **None** is no color. An icon of the tree or of a tab takes the color only
 * when it comes from the collection or the database: the connection's color alone stays on its island, its group of
 * tabs and its card (D69). The core keeps the maps of colors in step when one is set, and when Datardo renames or
 * drops what they name (`core/features/src/tree/color_of.rs`).
 */
import type { ColorMap, ConnectionColor, OwnColor } from '../../shared/color';

/** What `colorOf` needs of a connection. */
export interface ColoredConnection {
  readonly color?: ConnectionColor | undefined;
  readonly databaseColors?: ColorMap | undefined;
  readonly collectionColors?: ColorMap | undefined;
}

/**
 * What a color is looked up for: a database (a MongoDB one by its name, a Redis one by its number), or a collection,
 * a view or a bucket of a MongoDB database. A namespace or a key of Redis is its database's.
 */
export type ColorTarget =
  | { readonly kind: 'database'; readonly database: string | number }
  | { readonly kind: 'collection'; readonly database: string; readonly collection: string }
  | { readonly kind: 'bucket'; readonly database: string; readonly bucket: string };

/** Where a color comes from. */
export type ColorSource = 'collection' | 'database' | 'connection';

/** The color something takes, with where it comes from; `color` absent for no color. */
export interface TakenColor {
  readonly color?: ConnectionColor;
  readonly from: ColorSource;
}

/** The key of a database in `databaseColors`: its name, or a Redis database's number written in decimal. */
export function databaseKey(database: string | number): string {
  return typeof database === 'number' ? String(database) : database;
}

/** The key of a collection in `collectionColors`: a database's name has no `.`, so the first one separates the two. */
export function collectionKey(database: string, collection: string): string {
  return `${database}.${collection}`;
}

/** The collection whose color a GridFS bucket takes: its `.files` one. */
export function bucketCollection(bucket: string): string {
  return `${bucket}.files`;
}

/** The key of a target's own entry in `collectionColors`; none for a database. */
function ownCollectionKey(target: ColorTarget): string | undefined {
  switch (target.kind) {
    case 'database':
      return undefined;
    case 'collection':
      return collectionKey(target.database, target.collection);
    case 'bucket':
      return collectionKey(target.database, bucketCollection(target.bucket));
  }
}

function taken(own: OwnColor, from: ColorSource): TakenColor {
  return own === 'none' ? { from } : { color: own, from };
}

/**
 * Feature: tree.color-of — the color a target takes and where it comes from: the collection's entry wins, then the
 * database's, each a color or `none`; without either, the connection's color, or none.
 */
export function colorOf(connection: ColoredConnection, target: ColorTarget): TakenColor {
  const collection = ownCollectionKey(target);
  const ownOfCollection = collection === undefined ? undefined : connection.collectionColors?.[collection];
  if (ownOfCollection !== undefined) {
    return taken(ownOfCollection, 'collection');
  }
  const ownOfDatabase = connection.databaseColors?.[databaseKey(target.database)];
  if (ownOfDatabase !== undefined) {
    return taken(ownOfDatabase, 'database');
  }
  return connection.color === undefined ? { from: 'connection' } : { color: connection.color, from: 'connection' };
}

/** The color of an icon of the tree or of a tab: only when it comes from the collection or the database. */
export function iconColor(connection: ColoredConnection, target: ColorTarget): ConnectionColor | undefined {
  const found = colorOf(connection, target);
  return found.from === 'connection' ? undefined : found.color;
}

/** The icon's color as a field of what draws it: `{ color }`, or nothing when the icon keeps its usual color. */
export function iconColored(connection: ColoredConnection, target: ColorTarget): { readonly color?: ConnectionColor } {
  const color = iconColor(connection, target);
  return color === undefined ? {} : { color };
}

/**
 * The color both sides of a comparison share, or the only color one side has, or none: two sides of different colors
 * take none.
 */
export function sharedColor(sides: readonly (ConnectionColor | undefined)[]): ConnectionColor | undefined {
  const colors = [...new Set(sides.filter((each): each is ConnectionColor => each !== undefined))];
  return colors.length === 1 ? colors[0] : undefined;
}
