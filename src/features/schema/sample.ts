/**
 * Feature: schema.sample
 *
 * Reads the documents the Schema section analyzes, a random sample of them when more match the filter than the size
 * chosen in **Sample**, and gives them to `schema.analyze`. The read runs in the core
 * (`core/features/src/schema/sample.rs`); the window keeps the sizes **Sample** offers and the shape of the result.
 */
import type { SchemaSummary } from './types';

/** The sizes of **Sample**. */
export const sampleSizes: readonly number[] = [100, 1000, 10_000];

/** The size chosen at first. */
export const firstSampleSize = 1000;

/** What the Schema section shows of a sample. */
export interface SampleResult {
  readonly summary: SchemaSummary;
  /** The documents that match: the count, or the documents read when that is larger, as an estimate can be. */
  readonly outOf: number;
  readonly milliseconds: number;
}
