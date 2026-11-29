/**
 * What the tests of the explain area read: the explains recorded from MongoDB 8.2 (`test/fixtures/replies/`, R11.3),
 * as the engine gives them back in canonical Extended JSON, and `Int32` values.
 * `test/integration/explain/record-replies.test.ts` says the collection and the query of each.
 * The sharded explains and the worked examples of the cards are written by hand in the tests, from the shapes the
 * cards and MongoDB's documentation give: no sharded cluster is started to record them.
 */
import type { Json } from '../../../src/shared/engine-request';
import { mongoReply } from '../connection/replies';

/** A recorded explain: `find-collscan`, `find-ixscan-sort`, `aggregate-group`, … */
export function explainReply(name: string): Json {
  return mongoReply(`mongodb-8.2-explain-${name}`);
}

/** An Int32 of canonical Extended JSON. */
export function int(value: number): Json {
  return { $numberInt: String(value) };
}
