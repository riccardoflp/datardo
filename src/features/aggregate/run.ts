/**
 * Feature: aggregate.run
 *
 * Sends the pipeline, up to the stage shown, and reads a page of its output with its count. The read runs in the core
 * (`core/features/src/aggregate/run.rs`); the window keeps the shape of what it gives: the documents of the page, in
 * canonical Extended JSON, and the count.
 */
import type { Json } from '../../shared/engine-request';

/**
 * A page of the output, and how many documents the output has; `count` is absent when it is unknown. `failure` is the
 * server's message when the page failed: it is shown above the table, which keeps what it showed.
 */
export interface PipelineOutput {
  readonly documents: readonly Json[];
  readonly count?: number;
  readonly failure?: string;
}
