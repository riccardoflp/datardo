/**
 * Feature: aggregate.move-stage
 *
 * Changes the place of a stage among the others: **Move left** and **Move right** on a card, and the commands
 * `aggregate.move-stage:left` and `aggregate.move-stage:right`. The feature runs in the core
 * (`core/features/src/aggregate/move_stage.rs`); the window keeps whether a stage can move ({@link canMove}), to offer
 * the buttons.
 */
import { type PipelineEditor } from './types';

/** Whether **Move left** (`left`) or **Move right** (`right`) is enabled for the stage at `index`. */
export function canMove(editor: PipelineEditor, index: number, direction: 'left' | 'right'): boolean {
  return direction === 'left' ? index > 0 : index < editor.stages.length - 1;
}
