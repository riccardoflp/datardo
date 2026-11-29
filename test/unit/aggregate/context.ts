/**
 * What the tests of the aggregate area build their inputs from: the pipeline editor of some stages, and the reader of
 * a question a feature returns.
 */
import type { Outcome } from '../../../src/shared/feature';
import type { Question } from '../../../src/shared/question';
import type { PipelineEditor, Stage } from '../../../src/features/aggregate/types';

/** An editor of these stages, with the stage shown (from 0) when given. */
export function editorOf(stages: readonly Stage[], shown?: number): PipelineEditor {
  return shown === undefined ? { stages } : { stages, shown };
}

/** The question of an outcome, which must be one. */
export function questionOf(outcome: Outcome): Question {
  if (outcome.kind !== 'ask') {
    throw new Error(`Expected a question, got ${JSON.stringify(outcome)}`);
  }
  return outcome.question;
}
