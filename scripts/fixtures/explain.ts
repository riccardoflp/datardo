// Writes the JSON fixtures of the Rust explain tests: node scripts/run-ts.mjs "$PWD" scripts/fixtures/explain.ts core/features/tests/fixtures/explain
/**
 * Writes the fixtures of the Rust port of `explain.summary` and `explain.shards`: for each test of
 * `test/unit/explain/summary.test.ts` and `shards.test.ts` that reads a summary, the explain output and the summary
 * TypeScript gives of it, by the name of the test.
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { explainSummary } from '../../src/features/explain/summary';
import type { Json } from '../../src/shared/engine-request';
import { findSortedInMemory, findWithoutIndex } from '../../test/unit/explain/examples';
import { explainReply, int } from '../../test/unit/explain/replies';

const out = process.argv[process.argv.length - 1] ?? '.';

const slotBased: Json = {
  queryPlanner: {
    winningPlan: {
      queryPlan: { stage: 'FETCH', inputStage: { stage: 'IXSCAN', indexName: 'x_1' } },
      slotBasedPlan: { stages: '[1] ixseek' },
    },
  },
  executionStats: { nReturned: int(1), executionStages: { stage: 'nlj', nReturned: int(1) } },
};

const aggregate: Json = {
  stages: [
    {
      $cursor: {
        queryPlanner: { winningPlan: { stage: 'IXSCAN', indexName: 'status_1' } },
        executionStats: { nReturned: int(10), totalKeysExamined: int(10), totalDocsExamined: int(10) },
      },
      nReturned: int(10),
    },
    { $group: { _id: '$customer' }, nReturned: int(4), executionTimeMillisEstimate: int(2) },
    { $sort: { sortKey: { _id: int(1) } }, nReturned: int(4) },
  ],
};

const twoInputs: Json = {
  queryPlanner: {
    winningPlan: {
      stage: 'SORT',
      inputStage: {
        stage: 'FETCH',
        inputStage: {
          stage: 'OR',
          inputStages: [
            { stage: 'IXSCAN', indexName: 'a_1' },
            { stage: 'IXSCAN', indexName: 'c_1' },
          ],
        },
      },
    },
  },
};

function nested(levels: number): Json {
  let value: Json = { queryPlanner: { winningPlan: { stage: 'COLLSCAN' } } };
  for (let level = 0; level < levels; level += 1) {
    value = { inner: value };
  }
  return value;
}

const oneShard: Json = {
  queryPlanner: {
    winningPlan: { stage: 'SINGLE_SHARD', shards: [{ shardName: 'rs0', winningPlan: { stage: 'COLLSCAN' } }] },
  },
};

const twoShards: Json = {
  queryPlanner: {
    winningPlan: {
      stage: 'SHARD_MERGE',
      shards: [
        {
          shardName: 'sh1',
          winningPlan: { stage: 'FETCH', inputStage: { stage: 'IXSCAN', indexName: 'a_1' } },
          rejectedPlans: [{ stage: 'COLLSCAN' }],
        },
        { shardName: 'sh2', winningPlan: { stage: 'COLLSCAN' }, rejectedPlans: [] },
      ],
    },
  },
  executionStats: {
    nReturned: int(5),
    totalDocsExamined: int(40),
    executionStages: {
      stage: 'SHARD_MERGE',
      nReturned: int(5),
      shards: [
        {
          shardName: 'sh1',
          nReturned: int(2),
          totalKeysExamined: int(2),
          totalDocsExamined: int(2),
          executionStages: {
            stage: 'FETCH',
            nReturned: int(2),
            inputStage: { stage: 'IXSCAN', indexName: 'a_1', keysExamined: int(2) },
          },
        },
        { shardName: 'sh2', nReturned: int(3), totalDocsExamined: int(38), executionStages: { stage: 'filter' } },
      ],
    },
  },
};

const plan = (stage: string): Json => ({ queryPlanner: { winningPlan: { stage } } });

/** The explain outputs of each test, by the name of the test. */
const cases: Readonly<Record<string, readonly Json[]>> = {
  'sums up a find with no index': [findWithoutIndex],
  'sums up a find served by an index and sorted in memory': [findSortedInMemory],
  'makes the tree of the slot-based engine from the queryPlan': [slotBased],
  'sums up an aggregate': [aggregate],
  'gives a stage with two inputs its two children': [twoInputs],
  'gives an empty summary and never fails': [null, 42, 'x', {}, { ok: 1 }],
  'lists an index used by two stages once': [
    {
      queryPlanner: {
        winningPlan: {
          stage: 'OR',
          inputStages: [
            { stage: 'IXSCAN', indexName: 'a_1' },
            { stage: 'IXSCAN', indexName: 'a_1' },
          ],
        },
      },
    },
  ],
  'counts only a stage named SORT as an in-memory sort': [plan('SORT_KEY_GENERATOR'), plan('SORT_MERGE'), plan('SORT')],
  'treats a queryPlanner nested in nine objects as none, and finds it in eight': [nested(9), nested(8)],
  'leaves out a number given as a Long rather than showing it as 0': [
    {
      queryPlanner: { winningPlan: { stage: 'COLLSCAN' } },
      executionStats: {
        nReturned: { $numberLong: '3' },
        totalDocsExamined: int(9),
        executionStages: { stage: 'COLLSCAN', nReturned: { $numberLong: '3' }, docsExamined: int(9) },
      },
    },
  ],
  'reads a recorded COLLSCAN of MongoDB 8.2': [explainReply('find-collscan')],
  'reads a recorded IXSCAN sorted in memory, with its rejected plan': [explainReply('find-ixscan-sort')],
  'reads a recorded plan with two inputs under SUBPLAN': [explainReply('find-or')],
  'reads a recorded find by _id served by the express path': [explainReply('find-id')],
  'reads a recorded aggregate whose $group runs in the slot-based engine': [explainReply('aggregate-group')],
  'reads a recorded aggregate whose later stages run outside the query': [explainReply('aggregate-cursor')],
  'gives one shard without statistics its plan under a SHARD node': [oneShard],
  'gives each of two shards its numbers and its plan': [twoShards],
};

const written = Object.entries(cases).map(([name, outputs]) => ({
  name,
  outputs: outputs.map((output) => ({ output, summary: JSON.parse(JSON.stringify(explainSummary(output))) as Json })),
}));
mkdirSync(out, { recursive: true });
writeFileSync(`${out}/summaries.json`, `${JSON.stringify(written, null, 2)}\n`);
