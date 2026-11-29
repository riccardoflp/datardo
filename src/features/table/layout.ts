/**
 * Feature: table.layout
 *
 * Applies the remembered layout of a collection to the columns found in a page: the hidden columns removed, the
 * others in the order wanted, the pinned top-level columns first, the widths set by hand.
 */
import { leafCount } from './detect-columns';
import type { ColumnLayout, ColumnNode } from './types';

/** The narrowest a column can be made, in px. */
export const narrowestColumn = 40;

/** The columns to draw, and how many of the leading leaves are pinned. */
export interface Arranged {
  readonly columns: readonly ColumnNode[];
  readonly pinned: number;
}

function ordered(nodes: readonly ColumnNode[], layout: ColumnLayout): ColumnNode[] {
  const hidden = new Set(layout.hidden ?? []);
  const rank = new Map((layout.order ?? []).map((key, index) => [key, index]));
  const kept = nodes.flatMap((node): ColumnNode[] => {
    if (hidden.has(node.key)) {
      return [];
    }
    if (node.children === undefined) {
      return [node];
    }
    const children = ordered(node.children, layout);
    return children.length === 0 ? [] : [{ ...node, children }];
  });
  return kept
    .map((node, index) => ({ node, at: rank.get(node.key) ?? rank.size + index }))
    .sort((a, b) => a.at - b.at)
    .map((each) => each.node);
}

/**
 * Feature: table.layout
 *
 * The tree with the hidden columns removed (a group with every child hidden too), siblings in the order of the layout
 * and those not named after them in their natural order, pinned top-level columns first; and how many leaves are
 * pinned. Keys no column has are ignored.
 */
export function arrangedColumns(columns: readonly ColumnNode[], layout: ColumnLayout): Arranged {
  const sorted = ordered(columns, layout);
  const pinned = new Set(layout.pinned ?? []);
  const first = sorted.filter((node) => pinned.has(node.key));
  return {
    columns: [...first, ...sorted.filter((node) => !pinned.has(node.key))],
    pinned: first.reduce((sum, node) => sum + leafCount(node), 0),
  };
}

/** The width of a leaf: the one set by hand, never less than 40 px; `undefined` for the automatic width. */
export function columnWidth(layout: ColumnLayout, key: string): number | undefined {
  const width = layout.widths?.[key];
  return width === undefined ? undefined : Math.max(narrowestColumn, width);
}
