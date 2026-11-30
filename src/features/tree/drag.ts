/**
 * Feature: tree.drag
 *
 * Databases, collections, views and GridFS buckets of a MongoDB connection dragged onto a database, a node of one of
 * its collections, the heading **Databases**, or a MongoDB connection of the connection switcher, which copies them
 * there after the questions and the confirmation of **Paste** (`transfer.paste`). Dragging a node of the selection
 * drags the selection; any other node is dragged alone, and the selection stays. A drop copies, never moves, does not
 * touch the tree clipboard, and does not change the current connection. Nodes that do not go together are dragged
 * with the pointer that refuses, and a drop says why.
 */
import type { ConnectionView } from '../../shared/connection';
import type { Json } from '../../shared/engine-request';
import type { ConnectionId } from '../../shared/ids';
import type { Target } from '../../shared/target';
import { copiedNodeOf, isCopied, notTogether, pasteTargetOf, type NotTogether } from './parts/clipboard';
import { selectedNodes } from './select';
import { text } from './text';
import { currentConnection, type NodeRef, type TreeInput, type TreeItem, type TreeNode } from './types';

/** What is dragged: the nodes, on which connection, and why they do not go together when they do not. */
export interface Dragged {
  readonly connection: ConnectionId;
  /** The lines dragged, by their identifiers. */
  readonly items: readonly string[];
  readonly refs: readonly NodeRef[];
  /** What `transfer.paste` is started with: `{ dragged: { connection, nodes } }`. */
  readonly args: Json;
  readonly refused?: NotTogether;
}

/** Where a drop goes: what `transfer.paste` is started on, the line highlighted, and what a screen reader hears. */
export interface DropTarget {
  readonly target: Target;
  /** The line that takes the drop: the database for one of its collections, views or buckets. */
  readonly highlight: string;
  readonly spoken: string;
}

/**
 * Feature: tree.drag — what dragging a line drags: the selection when the line is one of several selected, the line
 * alone otherwise; none for a line that is not dragged as a node (the heading, a pinned item, a page, a node of
 * Redis).
 */
export function draggedOf(input: TreeInput, items: readonly TreeItem[], item: string): Dragged | undefined {
  const connection = currentConnection(input.state);
  const line = items.find((each) => each.id === item);
  if (connection?.engine !== 'mongodb' || line?.kind !== 'node' || !isCopied(line.ref)) {
    return undefined;
  }
  const together = selectedNodes(input.island, items);
  const nodes: readonly TreeNode[] =
    together.length > 1 && together.some((each) => each.id === item)
      ? together.filter((each) => isCopied(each.ref))
      : [line];
  const refs = nodes.map((node) => node.ref);
  const copied = refs.flatMap((ref) => {
    const taken = copiedNodeOf(ref);
    return taken === undefined ? [] : [taken];
  });
  const refused = notTogether(refs);
  return {
    connection: connection.id,
    items: nodes.map((node) => node.id),
    refs,
    args: { dragged: { connection: connection.id, nodes: copied } },
    ...(refused === undefined ? {} : { refused }),
  };
}

/** The line of the database a node is in, or the node itself for a database and the heading. */
function databaseLine(items: readonly TreeItem[], line: TreeItem): string {
  if (line.kind !== 'node' || line.ref.kind === 'database') {
    return line.id;
  }
  const database = 'database' in line.ref ? line.ref.database : undefined;
  return (
    items.find((each) => each.kind === 'node' && each.ref.kind === 'database' && each.ref.database === database)?.id ??
    line.id
  );
}

/**
 * Feature: tree.drag — where a drop on a line of the tree goes; none when the line takes no drop: a line of a
 * read-only connection, a line dragged, a line that is not a node of **Databases**, and for databases dragged anything
 * but a database or the heading.
 */
export function dropOnLine(
  input: TreeInput,
  items: readonly TreeItem[],
  dragged: Dragged,
  onto: string,
): DropTarget | undefined {
  const connection = currentConnection(input.state);
  const line = items.find((each) => each.id === onto);
  if (connection === undefined || connection.engine !== 'mongodb' || connection.readOnly || line === undefined) {
    return undefined;
  }
  if (dragged.items.includes(onto)) {
    return undefined;
  }
  const ref: NodeRef | undefined =
    line.kind === 'node' ? line.ref : line.kind === 'heading' ? { kind: 'heading', part: line.part } : undefined;
  const target = ref === undefined ? undefined : pasteTargetOf(connection.id, ref);
  const databases = dragged.refs.some((each) => each.kind === 'database');
  if (ref === undefined || target === undefined || (databases && ref.kind !== 'database' && ref.kind !== 'heading')) {
    return undefined;
  }
  const spoken =
    target.kind === 'database'
      ? text.drag.pasteInto(`${connection.name} › ${target.database}`)
      : text.drag.pasteOn(connection.name);
  return { target, highlight: databaseLine(items, line), spoken };
}

/**
 * Feature: tree.drag — where a drop on a connection of the connection switcher goes: that connection, whose database
 * `transfer.paste` asks for; none on a Redis connection or a read-only one.
 */
export function dropOnConnection(
  connection: Pick<ConnectionView, 'id' | 'name' | 'engine' | 'readOnly'>,
): DropTarget | undefined {
  if (connection.engine !== 'mongodb' || connection.readOnly) {
    return undefined;
  }
  return {
    target: { kind: 'connection', connection: connection.id },
    highlight: connection.id,
    spoken: text.drag.pasteOn(connection.name),
  };
}
