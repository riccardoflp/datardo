// Writes the JSON fixture of the Rust explain.run tests: node scripts/run-ts.mjs "$PWD" scripts/fixtures/explain-results.ts core/features/tests/fixtures/explain
/**
 * Writes the fixture of the Rust port of `explain.run`'s `parse`: for explains of `test/unit/explain/show.test.ts`, the
 * result TypeScript parses, by name, to compare whole.
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { parse } from '../../src/features/explain/run';
import type { Json } from '../../src/shared/engine-request';
import { findSortedInMemory, findWithoutIndex } from '../../test/unit/explain/examples';
import { explainReply } from '../../test/unit/explain/replies';

const out = process.argv[process.argv.length - 1] ?? '.';

const findArgs = { mode: 'find', query: { filter: '{ status: "paid" }' } };
const sortedArgs = { mode: 'find', query: { filter: '{ status: "paid" }', sort: '{ createdAt: -1 }' } };

const cases: readonly (readonly [string, Json, Json])[] = [
  ['find-collscan', explainReply('find-collscan'), findArgs],
  ['find-ixscan', explainReply('find-ixscan'), findArgs],
  ['find-ixscan-sort', explainReply('find-ixscan-sort'), sortedArgs],
  ['find without index', findWithoutIndex, findArgs],
  ['find sorted in memory', findSortedInMemory, sortedArgs],
  ['aggregate-cursor', explainReply('aggregate-cursor'), { mode: 'aggregate' }],
  ['nothing recognized', { something: 'else', ok: 1 }, findArgs],
];

const results = cases.map(([name, output, args]) => ({ name, output, args, result: parse([output], args) }));

mkdirSync(out, { recursive: true });
writeFileSync(join(out, 'results.json'), `${JSON.stringify(results, null, 2)}\n`);
