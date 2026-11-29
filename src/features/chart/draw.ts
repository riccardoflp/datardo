/**
 * Feature: chart.draw
 *
 * Runs the aggregation of a chart: the documents chosen by **Data**, then the stages of `chart.pipeline`. The read runs
 * in the core (`core/features/src/chart/draw.rs`); the window keeps what a chart is drawn of ({@link DrawArgs}) and the
 * reading of the query bar's texts and of the pipeline editor as values, which the Code section writes code from.
 */
import type { Json } from '../../shared/engine-request';
import { stagesOfEditor } from '../aggregate/edit-as-text';
import type { Makers } from '../aggregate/mongosh/helpers';
import { valueOf } from '../aggregate/mongosh/parse';
import { emptyEditor, readEditor, stageName, upToIndex } from '../aggregate/types';
import type { ChartInput, ChartSource, EditorStage, JsonDocument, ParsedText } from './types';

/**
 * What a chart is drawn of: the collection or view of the tab, what the controls hold, and **Data**. The window sends
 * **Data** as texts, `data` with the filter of the query bar as typed and the pipeline of the editor
 * (`editorJson`), which are read here as `query.parse` reads them; `source` gives them already read.
 */
export interface DrawArgs {
  readonly connection: string;
  readonly database: string;
  readonly collection: string;
  /** The collection tab, whose options are kept with it once drawn. */
  readonly tab?: string;
  readonly input: ChartInput;
  readonly source?: ChartSource;
  readonly data?: 'filter' | 'pipeline';
  readonly filter?: string;
  readonly pipeline?: Json;
}

/** A text of the query bar or the body of a stage, read as `query.parse` reads it: nothing typed, a value, or why not. */
export function parsedText(typed: string, makers: Makers): ParsedText {
  if (typed.trim() === '') {
    return { kind: 'empty' };
  }
  const parsed = valueOf(typed, makers);
  return parsed.ok ? { kind: 'value', value: parsed.value } : { kind: 'invalid', message: parsed.message };
}

/**
 * The stages of the pipeline editor as sent (`editorJson`), each body read, and the stage shown (the last while the
 * text is shown); or why the text of the editor is not a pipeline.
 */
export function editorStages(
  pipeline: Json | undefined,
  makers: Makers,
): { readonly stages: readonly EditorStage[]; readonly shown: number } | { readonly invalid: string } {
  const editor = readEditor(pipeline) ?? emptyEditor;
  const read = stagesOfEditor(editor, makers);
  if (!read.ok) {
    return { invalid: read.message };
  }
  const stages = read.stages.map((stage) => ({
    name: stageName(stage),
    body: parsedText(stage.body, makers),
    enabled: stage.enabled,
  }));
  return { stages, shown: editor.text === undefined ? upToIndex(editor) : stages.length - 1 };
}

/** **Data** of the arguments, read: the documents of the filter, or the pipeline up to the stage shown. */
export function sourceOf(draw: DrawArgs, makers: Makers): ChartSource | { readonly invalid: string } {
  if (draw.source !== undefined) {
    return draw.source;
  }
  if (draw.data === 'pipeline') {
    const read = editorStages(draw.pipeline, makers);
    return 'invalid' in read ? read : { kind: 'pipeline', stages: read.stages, shown: read.shown };
  }
  return { kind: 'filter', filter: parsedText(draw.filter ?? '', makers) };
}

/** The stages of the editor that are sent: the enabled ones up to the stage shown, or the first that does not parse. */
export type BuiltStages =
  | { readonly kind: 'stages'; readonly stages: readonly JsonDocument[] }
  | { readonly kind: 'invalid'; readonly message: string };

/** The enabled stages up to the stage shown, each as one document with the name of the stage and its body. */
export function builtStages(stages: readonly EditorStage[], shown: number): BuiltStages {
  const built: JsonDocument[] = [];
  for (const stage of stages.slice(0, shown + 1).filter((each) => each.enabled)) {
    if (stage.body.kind === 'invalid') {
      return { kind: 'invalid', message: `${stage.name}: ${stage.body.message}` };
    }
    built.push({ [stage.name]: stage.body.kind === 'value' ? stage.body.value : {} });
  }
  return { kind: 'stages', stages: built };
}
