/**
 * What the tests of the schema area read: the replies recorded from MongoDB 8.2 (`test/fixtures/replies/`, R11.3) for
 * the samples of `test/integration/schema/record-replies.test.ts`, the summaries the analysis gives of the documents of
 * the tests (`summaries.json`), and values as canonical Extended JSON.
 */
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import type { SchemaSummary } from '../../../src/features/schema/types';
import type { Json } from '../../../src/shared/engine-request';
import { mongoReply } from '../connection/replies';

/** A recorded reply of the schema area: `worked-example-documents`, `paid-count`, `every-type-documents`, … */
export function schemaReply(name: string): Json {
  return mongoReply(`mongodb-8.2-schema-${name}`);
}

/** The documents of a recorded sample. */
export function schemaDocuments(name: string): readonly Json[] {
  const reply: Json = schemaReply(`${name}-documents`);
  if (!Array.isArray(reply)) {
    throw new Error(`The recorded documents of ${name} are not a list`);
  }
  return reply as readonly Json[];
}

/**
 * The summaries `schema.analyze` gives of the documents of the tests, by the SHA-1 of the JSON of the documents. The
 * analysis runs in the core (`core/features/src/schema/analyze.rs`); these are what it gave when it ran here too.
 */
const summaries = JSON.parse(readFileSync(join(import.meta.dirname, 'summaries.json'), 'utf8')) as readonly {
  readonly test: string;
  readonly documents: string;
  readonly summary: SchemaSummary;
}[];

/** The summary of the analysis of `documents`, as `schema.analyze` gives it. */
export function summaryOf(documents: readonly Json[]): SchemaSummary {
  const key = createHash('sha1').update(JSON.stringify(documents)).digest('hex');
  const found = summaries.find((each) => each.documents === key);
  if (found === undefined) {
    throw new Error(`No summary of the documents ${key} in summaries.json.`);
  }
  return found.summary;
}

/** An Int32 of canonical Extended JSON. */
export function int(value: number): Json {
  return { $numberInt: String(value) };
}
