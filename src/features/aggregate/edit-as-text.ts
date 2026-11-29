/**
 * Feature: aggregate.edit-as-text
 *
 * Switches between the stage list and one editor with the whole pipeline. The feature runs in the core
 * (`core/features/src/aggregate/edit_as_text.rs`); the window keeps the reading of the stages of the editor as values
 * ({@link stagesOfEditor}), the stages of the text when it is shown, for the features that draw or write code from
 * them.
 */
import { pipelineStages } from './from-text';
import type { Makers } from './mongosh/helpers';
import { text } from './text';
import { pipelineText } from './to-text';
import type { PipelineEditor, Stage } from './types';

/** The stages an editor holds: those of its text while the text is shown and was changed, else its own. */
export type EditorStages =
  | { readonly ok: true; readonly stages: readonly Stage[]; readonly changed: boolean }
  | { readonly ok: false; readonly message: string };

/** The stages of the editor; while the text is shown, those of the text, or why the text is not a pipeline. */
export function stagesOfEditor(editor: PipelineEditor, makers: Makers): EditorStages {
  if (editor.text === undefined || editor.text.value === pipelineText(editor.stages)) {
    return { ok: true, stages: editor.stages, changed: false };
  }
  const read = pipelineStages(editor.text.value, makers);
  return read.ok
    ? { ok: true, stages: read.stages, changed: true }
    : { ok: false, message: text.errors.invalidPipeline(read.message) };
}
