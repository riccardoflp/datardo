/**
 * Feature: aggregate.show-stage
 *
 * Shows in the table what the pipeline returns up to one stage, or the whole pipeline. The feature runs in the core
 * (`core/features/src/aggregate/show_stage.rs`); the window keeps the number each card shows ({@link numberLabel}).
 */
import { text } from './text';
import { type PipelineEditor } from './types';

/** The name the number of a stage has for a screen reader. */
export function numberLabel(editor: PipelineEditor, index: number): string {
  return editor.shown === index ? text.editor.previewing : text.editor.showUpTo;
}
