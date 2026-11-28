// Writes the JSON fixture of the Rust tests of the structure comparison page:
// node scripts/run-ts.mjs "$PWD" scripts/fixtures/structure-show.ts core/features/tests/fixtures/structure
// npx prettier --write core/features/tests/fixtures/structure
/**
 * Writes the fixture of the Rust port of `structure.show`: the outcomes of its plan, and the differences of the test
 * of ⇄ before and after.
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import type { Json } from '../../src/shared/engine-request';
import type { Context } from '../../src/shared/feature';
import { connectionId } from '../../src/shared/ids';
import { plan } from '../../src/features/structure/show';
import { diffStructure } from '../../src/features/structure/steps';
import { collection, contextWith, database, view as viewOf } from '../../test/unit/structure/build';

const out = process.argv[process.argv.length - 1] ?? '.';

/** The calls of the plan the tests make, by name. */
const calls: Readonly<Record<string, { context: Context; answers: Record<string, unknown> }>> = {
  database: { context: contextWith('structure.show'), answers: {} },
  node: {
    context: { ...contextWith('structure.show'), target: { kind: 'connection', connection: connectionId('c-dev') } },
    answers: { args: { connection: 'c-dev', database: 'shop' } },
  },
  app: { context: { ...contextWith('structure.show'), target: { kind: 'app' } }, answers: {} },
};

const swapLeft = database([collection('orders'), viewOf('recent', 'orders')]);
const swapRight = database([collection('orders'), collection('legacy')]);

const fixture = {
  calls: Object.fromEntries(
    Object.entries(calls).map(([name, call]) => [
      name,
      {
        target: call.context.target as unknown as Json,
        answers: call.answers as Json,
        outcome: plan(call.context, call.answers) as unknown as Json,
      },
    ]),
  ),
  swap: {
    before: diffStructure(swapLeft, swapRight).differences as unknown as Json,
    after: diffStructure(swapRight, swapLeft).differences as unknown as Json,
  },
};

mkdirSync(out, { recursive: true });
writeFileSync(`${out}/show.json`, `${JSON.stringify(fixture, null, 2)}\n`);
