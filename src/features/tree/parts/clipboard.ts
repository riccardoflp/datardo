/**
 * What **Cut**, **Copy**, **Paste** and a drag of the tree share (`tree.copy`, `tree.cut`, `transfer.paste`,
 * `transfer.move`, `tree.drag`): what the tree clipboard holds, as the core remembers it under `tree.copy`; the node as
 * **Copy** takes it; where a **Paste** on a node goes; and whether nodes go together (`tree.paste-plan`, rule 1).
 */
import type { Json } from '../../../shared/engine-request';
import type { ConnectionId } from '../../../shared/ids';
import type { AppState } from '../../../shared/state';
import type { Target } from '../../../shared/target';
import type { NodeRef } from '../types';

/** The key the core remembers the tree clipboard under (`state.runner.remembered`). */
export const treeClipboardKey = 'tree.copy';

/** A collection or a view on the tree clipboard; `bucket` when it is a half of a copied GridFS bucket. */
export interface ClipboardCollection {
  readonly name: string;
  readonly view?: boolean;
  readonly bucket?: string;
}

/** What the tree clipboard holds: databases of one connection, or collections and views of one database. */
export type TreeClipboard =
  | {
      readonly connection: ConnectionId;
      readonly cut: boolean;
      readonly kind: 'databases';
      readonly databases: readonly string[];
    }
  | {
      readonly connection: ConnectionId;
      readonly cut: boolean;
      readonly kind: 'collections';
      readonly database: string;
      readonly collections: readonly ClipboardCollection[];
    };

function isRecord(value: unknown): value is Readonly<Record<string, unknown>> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

/** What the tree clipboard holds now; none before the first **Copy**, and once what was cut has moved. */
export function treeClipboardOf(state: AppState): TreeClipboard | undefined {
  const held: unknown = state.runner.remembered[treeClipboardKey];
  if (!isRecord(held) || typeof held['connection'] !== 'string') {
    return undefined;
  }
  if (held['kind'] === 'databases' && Array.isArray(held['databases'])) {
    return held as unknown as TreeClipboard;
  }
  if (held['kind'] === 'collections' && Array.isArray(held['collections'])) {
    return held as unknown as TreeClipboard;
  }
  return undefined;
}

/** A node as **Copy**, **Cut** and a drag take it (`{ database, collection?, view?, bucket? }`); none for the others. */
export function copiedNodeOf(ref: NodeRef): Json | undefined {
  switch (ref.kind) {
    case 'database':
      return { database: ref.database };
    case 'collection':
      return {
        database: ref.database,
        collection: ref.name,
        ...(ref.collectionKind === 'view' ? { view: true } : {}),
      };
    case 'bucket':
      return { database: ref.database, bucket: ref.name };
    case 'redis-database':
    case 'namespace':
    case 'empty-databases':
    case 'pin':
    case 'page':
    case 'heading':
      return undefined;
  }
}

/** Whether a node can be copied, cut or dragged: a database, a collection, a view, a time series or a bucket. */
export function isCopied(ref: NodeRef): boolean {
  return copiedNodeOf(ref) !== undefined;
}

/**
 * Where a **Paste** or a drop on a node goes: the heading **Databases** gives the connection, whose database is asked
 * for collections; a database, or a collection, a view or a bucket of one, gives that database. None for the others.
 */
export function pasteTargetOf(connection: ConnectionId, ref: NodeRef): Target | undefined {
  switch (ref.kind) {
    case 'heading':
      return ref.part === 'databases' ? { kind: 'connection', connection } : undefined;
    case 'database':
    case 'collection':
    case 'bucket':
      return { kind: 'database', connection, database: ref.database };
    case 'redis-database':
    case 'namespace':
    case 'empty-databases':
    case 'pin':
    case 'page':
      return undefined;
  }
}

/**
 * Whether **Paste** is offered on a node: with databases on the tree clipboard, on the heading **Databases** and on a
 * database; with collections, views or buckets, on those nodes too.
 */
export function offersPaste(clipboard: TreeClipboard | undefined, ref: NodeRef): boolean {
  if (clipboard === undefined) {
    return false;
  }
  if (clipboard.kind === 'databases') {
    return (ref.kind === 'heading' && ref.part === 'databases') || ref.kind === 'database';
  }
  return pasteTargetOf(clipboard.connection, ref) !== undefined;
}

/** Why nodes do not go together (`tree.paste-plan`, rule 1): databases and collections, or several databases. */
export type NotTogether = 'mixed' | 'several-databases';

/** Why the nodes cannot be copied, cut or dragged together; none when they can. */
export function notTogether(refs: readonly NodeRef[]): NotTogether | undefined {
  const copied = refs.filter(isCopied);
  const databases = copied.filter((ref) => ref.kind === 'database');
  if (databases.length > 0 && databases.length < copied.length) {
    return 'mixed';
  }
  if (databases.length > 0) {
    return undefined;
  }
  const of = new Set(
    copied.flatMap((ref) => (ref.kind === 'collection' || ref.kind === 'bucket' ? [ref.database] : [])),
  );
  return of.size > 1 ? 'several-databases' : undefined;
}
