/**
 * Feature: aggregate.sort-column
 *
 * A click on a column header sorts the output shown, by adding or changing a `$sort` stage at the point the table
 * shows. The feature runs in the core (`core/features/src/aggregate/sort_column.rs`); the window keeps the element of
 * the table that starts it and the direction each column header shows ({@link sortDirections}).
 */
import type { Json } from '../../shared/engine-request';
import { valueOf } from './mongosh/parse';
import { stageName, upToIndex, type PipelineEditor } from './types';

/** The element of the table whose header sorts the output of the pipeline. */
export const sortElement = 'aggregate.sort-column@table';

/** The direction of a field in a sort body: 1, -1, or 0 when it is not there or the body does not parse. */
function directionOf(body: string, field: string): number {
  const parsed = valueOf(body, {});
  if (!parsed.ok || typeof parsed.value !== 'object' || parsed.value === null || Array.isArray(parsed.value)) {
    return 0;
  }
  const direction: Json | undefined = (parsed.value as Readonly<Record<string, Json>>)[field];
  const inner = typeof direction === 'object' && direction !== null ? Object.values(direction)[0] : direction;
  const number = Number(inner);
  return number === 1 || number === -1 ? number : 0;
}

/**
 * The direction each field has in the sort at the point the table shows, for the `▲` and `▼` of the headers, as in
 * Find: the fields of the enabled `$sort` that is the stage shown, or the last stage; none otherwise.
 */
export function sortDirections(editor: PipelineEditor): ReadonlyMap<string, 1 | -1> {
  const stage = editor.stages[upToIndex(editor)];
  const directions = new Map<string, 1 | -1>();
  if (stage?.enabled !== true || stageName(stage) !== '$sort') {
    return directions;
  }
  const parsed = valueOf(stage.body, {});
  if (!parsed.ok || typeof parsed.value !== 'object' || parsed.value === null || Array.isArray(parsed.value)) {
    return directions;
  }
  for (const field of Object.keys(parsed.value)) {
    const direction = directionOf(stage.body, field);
    if (direction === 1 || direction === -1) {
      directions.set(field, direction);
    }
  }
  return directions;
}
