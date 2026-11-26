// Writes the JSON fixture of the Rust tests of the structure comparison page:
// node scripts/run-ts.mjs "$PWD" scripts/fixtures/structure-show.ts core/features/tests/fixtures/structure
// npx prettier --write core/features/tests/fixtures/structure
/**
 * Writes the fixture of the Rust port of `structure.show`: the states of the page the tests of
 * `test/unit/structure/show.test.ts` and `memory.test.ts` draw (with the comparisons `diffStructure` finds, as
 * `structure.steps` is not ported yet) and the view the TypeScript gave for each, the outcomes of its plan, and the
 * differences of the test of ⇄ before and after.
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import type { Json } from '../../src/shared/engine-request';
import type { Context } from '../../src/shared/feature';
import { connectionId } from '../../src/shared/ids';
import { plan, view, type StructurePageState } from '../../src/features/structure/show';
import { diffStructure } from '../../src/features/structure/steps';
import type { StructureComparison } from '../../src/features/structure/types';
import {
  collection,
  contextWith,
  database,
  devShop,
  differenceOf,
  index,
  int,
  prodShop,
  view as viewOf,
  workedExample,
} from '../../test/unit/structure/build';

const out = process.argv[process.argv.length - 1] ?? '.';

const connections = [
  { id: 'c-local', name: 'Local', readOnly: false },
  { id: 'c-prod', name: 'Production', readOnly: false },
  { id: 'c-dev', name: 'Dev', readOnly: false },
];

function comparisonOf(differences = workedExample()): StructureComparison {
  const counts = { same: 0, different: 0, 'only-left': 0, 'only-right': 0 };
  for (const difference of differences) {
    counts[difference.kind] += 1;
  }
  return { differences, counts, notes: [] };
}

function pageState(more: Partial<StructurePageState> = {}): StructurePageState {
  return {
    left: devShop,
    right: { connection: 'c-prod', database: 'shop' },
    connections,
    databases: ['admin', 'config', 'local', 'shop', 'shop_staging'],
    comparing: false,
    result: { comparison: comparisonOf(), milliseconds: 800 },
    showAll: false,
    folded: [],
    drops: false,
    swapping: false,
    ...more,
  };
}

const { result: _result, ...chosenNothing } = pageState({ right: { connection: 'c-dev' } });
const same = database([collection('orders', { indexes: [index('a_1', { a: int(1) })] })]);
const hidden = {
  comparison: diffStructure(
    database([collection('a', { indexes: [index('x_1', { x: int(1) })] }), collection('b')]),
    database([collection('a', { indexes: [index('x_1', { x: int(1) })] })]),
  ),
  milliseconds: 100,
};
const onlyLeft = { comparison: diffStructure(database([collection('a')]), database([])), milliseconds: 1 };
const applied = diffStructure(
  database([
    collection('orders', { indexes: [index('a_1', { a: int(1) }), index('b_1', { b: int(1) })] }),
    collection('users', { indexes: [index('c_1', { c: int(1) })] }),
  ]),
  database([collection('orders', { indexes: [index('z_1', { z: int(1) })] }), collection('users')]),
);
const collation = diffStructure(
  database([collection('orders', { options: { collation: { locale: 'fr' } } })]),
  database([collection('orders')]),
);
const status = differenceOf(workedExample(), 'orders', 'index', 'status_1');
const readOnly = connections.map((each) => (each.id === 'c-prod' ? { ...each, readOnly: true } : each));

/** The states of the page the tests draw, by name. */
const states: Readonly<Record<string, StructurePageState>> = {
  chosenNothing,
  noOtherDatabase: pageState({ right: { connection: 'c-dev' }, databases: ['admin', 'local', 'config', 'shop'] }),
  otherName: pageState({ right: { connection: 'c-dev', database: 'shop_staging' } }),
  counts: pageState({
    result: {
      comparison: { differences: [], counts: { same: 31, different: 4, 'only-left': 5, 'only-right': 3 }, notes: [] },
      milliseconds: 800,
    },
  }),
  same: pageState({ result: { comparison: diffStructure(same, same), milliseconds: 800 } }),
  hidden: pageState({ result: hidden }),
  hiddenAll: pageState({ result: hidden, showAll: true }),
  chipOnlyRight: pageState({ chip: 'only-right' }),
  chipSame: pageState({ chip: 'same' }),
  onlyLeftChipSame: pageState({ result: onlyLeft, chip: 'same' }),
  applied: pageState({ result: { comparison: applied, milliseconds: 1 } }),
  noCommand: pageState({
    result: { comparison: collation, milliseconds: 1 },
    selected: differenceOf(collation.differences, 'orders', 'options').id,
  }),
  status: pageState({ selected: status.id }),
  readOnly: pageState({ connections: readOnly }),
  comparing: pageState({ comparing: true, progress: { left: { done: 3, total: 12 } } }),
  swapping: pageState({ comparing: true, swapping: true }),
  progressText: {
    left: devShop,
    right: prodShop,
    connections: [],
    comparing: true,
    progressText: 'Reading the structures… left 3 of 12 collections, right …',
    showAll: false,
    folded: [],
    drops: false,
    swapping: false,
  },
};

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
  states: Object.fromEntries(
    Object.entries(states).map(([name, state]) => [
      name,
      { state: state as unknown as Json, view: view(state) as unknown as Json },
    ]),
  ),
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
