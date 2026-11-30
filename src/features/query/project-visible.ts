/**
 * Feature: query.project-visible
 *
 * **Project visible columns** writes into **Project** the columns the table shows, so that the query reads only those
 * fields; **Find** runs it.
 */
import type { JsonObject } from './mongosh/ejson';
import { int32 } from './mongosh/ejson';
import { formattedValue } from './format';
import type { Changed } from './mongosh/object-text';
import { text } from './text';
import { leaves } from '../table/detect-columns';
import { arrangedColumns } from '../table/layout';
import type { ColumnLayout, ColumnNode } from '../table/types';

/**
 * Feature: query.project-visible
 *
 * The projection of the columns the table shows, in its order, on one line: each visible column included, an expanded
 * one by the dotted paths of its visible columns; `_id: 0` at the end when no visible column is `_id` or under it,
 * since an inclusion keeps `_id` otherwise. With no visible column, the error of the bar and no text.
 */
export function visibleProjection(columns: readonly ColumnNode[], layout: ColumnLayout): Changed {
  const keys = leaves(arrangedColumns(columns, layout).columns).map((leaf) => leaf.node.key);
  if (keys.length === 0) {
    return { ok: false, error: text.projectVisible.noColumn };
  }
  const projection: Record<string, JsonObject> = {};
  for (const key of keys) {
    projection[key] = int32(1);
  }
  if (!keys.some((key) => key === '_id' || key.startsWith('_id.'))) {
    projection['_id'] = int32(0);
  }
  return { ok: true, text: formattedValue(projection) };
}
