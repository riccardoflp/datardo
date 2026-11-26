// Writes the JSON fixtures of the Rust explain.show tests: node scripts/run-ts.mjs "$PWD" scripts/fixtures/explain-views.ts core/features/tests/fixtures/explain
/**
 * Writes the fixtures of the Rust port of `explain.run`'s `parse` and `explain.show`'s `view`: for explains of
 * `test/unit/explain/show.test.ts`, the result TypeScript parses and the section it shows, by name, to compare whole.
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { parse } from '../../src/features/explain/run';
import { view, type ExplainSectionState } from '../../src/features/explain/show';
import type { Json } from '../../src/shared/engine-request';
import { findSortedInMemory, findWithoutIndex } from '../../test/unit/explain/examples';
import { explainReply } from '../../test/unit/explain/replies';

const out = process.argv[process.argv.length - 1] ?? '.';

const findArgs = { mode: 'find', query: { filter: '{ status: "paid" }' } };
const sortedArgs = { mode: 'find', query: { filter: '{ status: "paid" }', sort: '{ createdAt: -1 }' } };

const cases: readonly (readonly [string, Json, Json, Partial<ExplainSectionState>])[] = [
  ['find-collscan', explainReply('find-collscan'), findArgs, {}],
  ['find-collscan read-only', explainReply('find-collscan'), findArgs, { readOnly: true }],
  ['find-collscan raw', explainReply('find-collscan'), findArgs, { raw: true }],
  ['find-ixscan', explainReply('find-ixscan'), findArgs, {}],
  ['find-ixscan-sort', explainReply('find-ixscan-sort'), sortedArgs, {}],
  ['find without index', findWithoutIndex, findArgs, {}],
  ['find sorted in memory', findSortedInMemory, sortedArgs, {}],
  ['aggregate-cursor', explainReply('aggregate-cursor'), { mode: 'aggregate' }, {}],
  ['nothing recognized raw', { something: 'else', ok: 1 }, findArgs, { raw: true }],
];

const views = cases.map(([name, output, args, overrides]) => {
  const result = parse([output], args);
  const state: ExplainSectionState = {
    kind: result.kind,
    running: false,
    cancelled: false,
    raw: false,
    toggled: [],
    readOnly: false,
    view: false,
    result,
    ...overrides,
  };
  return { name, output, args, overrides, result, view: view(state) };
});

mkdirSync(out, { recursive: true });
writeFileSync(join(out, 'views.json'), `${JSON.stringify(views, null, 2)}\n`);
