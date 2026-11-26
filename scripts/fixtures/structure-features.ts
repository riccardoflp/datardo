// Writes the JSON fixture of the Rust tests of the structure area's Operations:
// node scripts/run-ts.mjs "$PWD" scripts/fixtures/structure-features.ts core/features/tests/fixtures/structure
// npx prettier --write core/features/tests/fixtures/structure
/**
 * Writes the fixture of the Rust port of `structure.apply`, `structure.copy-script` and
 * `structure.open-in-playground`: the answers each test of `test/unit/structure` starts them with (the differences
 * `diffStructure` finds, as `structure.steps` is not ported yet), whether the right connection is read-only, and what
 * the TypeScript returned, so that the Rust returns the same.
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import type { Json } from '../../src/shared/engine-request';
import type { Answers, Context, Outcome } from '../../src/shared/feature';
import { afterReplies, countsKey, dropsKey, plan as applyPlan } from '../../src/features/structure/apply';
import { plan as copyPlan } from '../../src/features/structure/copy-script';
import { plan as playgroundPlan } from '../../src/features/structure/open-in-playground';
import { diffStructure } from '../../src/features/structure/steps';
import type { StructureDifference } from '../../src/features/structure/types';
import {
  collection,
  contextWith,
  database,
  dev,
  differenceOf,
  index,
  int,
  pageStart,
  production,
  view,
  workedExample,
} from '../../test/unit/structure/build';

const out = process.argv[process.argv.length - 1] ?? '.';

const worked = workedExample();

/** The differences the tests start from, by name. */
const differences = {
  worked,
  named: diffStructure(
    database([collection('orders', { indexes: [index('byStatus', { status: int(1) })] })]),
    database([collection('orders', { indexes: [index('status_1', { status: int(1) })] })]),
  ).differences,
  twoDropped: diffStructure(database([]), database([collection('legacy'), collection('tmp')])).differences,
  onlyRight: diffStructure(
    database([collection('orders', { searchIndexes: [] })], { search: 'ok' }),
    database(
      [
        collection('orders', {
          indexes: [index('old_1', { old: int(1) })],
          searchIndexes: [{ name: 'default', type: 'search', definition: { mappings: { dynamic: true } } }],
        }),
        view('stale', 'orders'),
      ],
      { search: 'ok' },
    ),
  ).differences,
  creating: diffStructure(database([collection('a'), collection('b')]), database([])).differences,
  dropping: diffStructure(
    database([collection('a', { indexes: [] })]),
    database([collection('a', { indexes: [index('x_1', { x: int(1) }), index('y_1', { y: int(1) })] })]),
  ).differences,
  recentView: diffStructure(
    database([collection('orders'), view('recent', 'orders')]),
    database([collection('orders'), collection('recent')]),
  ).differences,
  collation: diffStructure(
    database([collection('a', { options: { collation: { locale: 'fr' } } }), collection('b')]),
    database([collection('a')]),
  ).differences,
  same: diffStructure(database([collection('orders')]), database([collection('orders')])).differences,
} satisfies Record<string, readonly StructureDifference[]>;

const id = (found: StructureDifference): string => found.id;
const statusIndex = id(differenceOf(worked, 'orders', 'index', 'status_1'));
const legacy = id(differenceOf(worked, 'legacy', 'collection'));
const pair = id(differenceOf(differences.named, 'orders', 'index', 'byStatus'));
const recent = id(differenceOf(differences.recentView, 'recent', 'view'));
const collation = id(differenceOf(differences.collation, 'a', 'options'));
const onlyRight = differences.onlyRight.filter((each) => each.kind === 'only-right').map(id);

/** A call: the feature, its answers, and whether the right connection, Production, is read-only. */
interface Call {
  readonly feature: 'structure.apply' | 'structure.copy-script' | 'structure.open-in-playground';
  readonly answers: Answers;
  readonly readOnly?: boolean;
}

const start = pageStart;

const calls: Readonly<Record<string, Call>> = {
  'apply.status-index': { feature: 'structure.apply', answers: start(worked, { chosen: [statusIndex] }) },
  'apply.named': { feature: 'structure.apply', answers: start(differences.named, { chosen: [pair] }) },
  'apply.question': { feature: 'structure.apply', answers: start(worked) },
  'apply.without': { feature: 'structure.apply', answers: start(worked, {}, { [dropsKey]: 'without' }) },
  'apply.including-read': { feature: 'structure.apply', answers: start(worked, {}, { [dropsKey]: 'including' }) },
  'apply.including': {
    feature: 'structure.apply',
    answers: start(worked, {}, { [dropsKey]: 'including', [countsKey]: { legacy: 1204 } }),
  },
  'apply.legacy': {
    feature: 'structure.apply',
    answers: start(worked, { chosen: [legacy] }, { [countsKey]: { legacy: 3 } }),
  },
  'apply.two-dropped': {
    feature: 'structure.apply',
    answers: start(differences.twoDropped, {}, { [countsKey]: { legacy: 1, tmp: 0 } }),
  },
  ...Object.fromEntries(
    onlyRight.map((each, at) => [
      `apply.only-right-${String(at)}`,
      { feature: 'structure.apply', answers: start(differences.onlyRight, { chosen: [each] }) },
    ]),
  ),
  'apply.creating': { feature: 'structure.apply', answers: start(differences.creating) },
  'apply.dropping': { feature: 'structure.apply', answers: start(differences.dropping) },
  'apply.recent-read': { feature: 'structure.apply', answers: start(differences.recentView, { chosen: [recent] }) },
  'apply.recent': {
    feature: 'structure.apply',
    answers: start(differences.recentView, { chosen: [recent] }, { [countsKey]: { recent: 0 } }),
  },
  'apply.collation-refused': {
    feature: 'structure.apply',
    answers: start(differences.collation, { chosen: [collation] }),
  },
  'apply.collation': { feature: 'structure.apply', answers: start(differences.collation) },
  'apply.read-only': { feature: 'structure.apply', answers: start(worked), readOnly: true },
  'apply.comparing': { feature: 'structure.apply', answers: start(worked, { comparing: true }) },
  'apply.swapped': {
    feature: 'structure.apply',
    answers: start(worked, {
      left: { connection: 'c-prod', database: 'shop' },
      right: { connection: 'c-dev', database: 'shop' },
    }),
  },
  'apply.gone': { feature: 'structure.apply', answers: start(worked, { chosen: ['gone'] }) },
  'apply.no-args': { feature: 'structure.apply', answers: { args: {} } },
  'copy.whole': { feature: 'structure.copy-script', answers: start(worked) },
  'copy.whole-drops': { feature: 'structure.copy-script', answers: start(worked, { drops: true }) },
  'copy.chosen-none': { feature: 'structure.copy-script', answers: start(worked, { chosen: [] }) },
  'copy.one': { feature: 'structure.copy-script', answers: start(worked, { difference: statusIndex }) },
  'copy.same': { feature: 'structure.copy-script', answers: start(differences.same) },
  'copy.read-only': { feature: 'structure.copy-script', answers: start(worked), readOnly: true },
  'copy.no-args': { feature: 'structure.copy-script', answers: { args: {} } },
  'playground.drops': { feature: 'structure.open-in-playground', answers: start(worked, { drops: true }) },
  'playground.whole': { feature: 'structure.open-in-playground', answers: start(worked) },
  'playground.read-only': { feature: 'structure.open-in-playground', answers: start(worked), readOnly: true },
  'playground.no-args': { feature: 'structure.open-in-playground', answers: { args: {} } },
};

function outcomeOf(call: Call): Outcome {
  const context: Context = call.readOnly
    ? contextWith(call.feature, [dev, production])
    : contextWith(call.feature);
  const planOf = { 'structure.apply': applyPlan, 'structure.copy-script': copyPlan };
  return call.feature === 'structure.open-in-playground'
    ? playgroundPlan(context, call.answers)
    : planOf[call.feature](context, call.answers);
}

const without = start(worked, {}, { [dropsKey]: 'without' });
const failure = { kind: 'error', message: 'Index build failed' };
const replies: Readonly<Record<string, readonly unknown[]>> = {
  'one-failed': [failure, {}, {}, {}],
  'all-applied': [{}, {}, {}, {}],
  'first-failed': [failure],
};

const fixture = {
  differences,
  calls: Object.fromEntries(
    Object.entries(calls).map(([name, call]) => [
      name,
      { ...call, readOnly: call.readOnly ?? false, outcome: outcomeOf(call) as unknown as Json },
    ]),
  ),
  afterReplies: Object.fromEntries(
    Object.entries(replies).map(([name, each]) => [
      name,
      {
        answers: without,
        replies: each as Json,
        after: afterReplies(contextWith('structure.apply'), without, each) as unknown as Json,
      },
    ]),
  ),
};

mkdirSync(out, { recursive: true });
writeFileSync(`${out}/features.json`, `${JSON.stringify(fixture, null, 2)}\n`);
