/**
 * Feature: aggregate.drop-condition
 *
 * A cell or a column header dragged from the table adds its condition to the pipeline at the point the table shows.
 * The feature runs in the core (`core/features/src/aggregate/drop_condition.rs`); the window keeps the element of the
 * table that takes the drop and where the condition goes ({@link dropTarget}). The window that started it then runs the
 * pipeline up to that stage (`aggregate.run`).
 */
import { text } from './text';
import { stageName, upToIndex, type PipelineEditor } from './types';

/** The element of the table a cell or a header is dragged from, onto the pipeline editor. */
export const dropElement = 'aggregate.drop-condition@table';

/** What the editor says while a cell is dragged over it: where the condition will go. */
export function dropTarget(editor: PipelineEditor): string {
  const index = upToIndex(editor);
  const stage = editor.stages[index];
  if (stage?.enabled === true && stageName(stage) === '$match') {
    return text.drop.into(index + 1);
  }
  return index < 0 ? text.drop.asNew : text.drop.after(index + 1);
}
