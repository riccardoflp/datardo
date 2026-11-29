/**
 * How the Explain section shows a sharded explain: the explain of two shards written by hand from the worked examples
 * of the card, and the summary the core gives of it (the fixture of `explain.summary`'s Rust tests).
 */
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { view } from '../../../src/features/explain/show';
import type { ExplainSummary } from '../../../src/features/explain/types';
import type { Json } from '../../../src/shared/engine-request';

/** The explain outputs of the Rust tests of `explain.summary`, with the summary of each, by the name of the test. */
const summaries = JSON.parse(
  readFileSync(
    join(import.meta.dirname, '..', '..', '..', 'core', 'features', 'tests', 'fixtures', 'explain', 'summaries.json'),
    'utf8',
  ),
) as readonly {
  readonly name: string;
  readonly outputs: readonly { readonly output: Json; readonly summary: ExplainSummary }[];
}[];

const [twoShards] =
  summaries.find((each) => each.name === 'gives each of two shards its numbers and its plan')?.outputs ?? [];

describe('explain.shards', () => {
  it('shows COLLSCAN, index a_1 and 1 rejected plan, and the rows of each shard', () => {
    if (twoShards === undefined) {
      throw new Error('No explain of two shards.');
    }
    const shown = view({
      kind: 'find',
      running: false,
      cancelled: false,
      raw: false,
      toggled: [],
      readOnly: false,
      view: false,
      result: { kind: 'find', output: twoShards.output, summary: twoShards.summary },
    });
    expect(shown.summary?.verdict.map((mark) => mark.text)).toEqual(['COLLSCAN', 'index a_1', '1 rejected plan']);
    const rows = shown.summary?.winningPlan?.rows ?? [];
    expect(rows.map((row) => [row.depth, row.stage, row.details])).toEqual([
      [0, 'SHARD_MERGE', ''],
      [1, '└ SHARD', 'shardName: "sh1"'],
      [2, '└ FETCH', ''],
      [3, '└ IXSCAN', 'indexName: "a_1"'],
      [1, '└ SHARD', 'shardName: "sh2"'],
      [2, '└ COLLSCAN', ''],
    ]);
  });
});
