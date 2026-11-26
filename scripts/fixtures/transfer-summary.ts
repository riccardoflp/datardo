// Writes the fixture of the Rust tests of the messages that end a fed plan:
// node scripts/run-ts.mjs "$PWD" scripts/fixtures/transfer-summary.ts core/features/tests/fixtures/transfer
// then: npx prettier --write core/features/tests/fixtures/transfer
/**
 * Writes what `fedSummary` returns for the calls of `test/unit/transfer/summary.test.ts`: the feature, the target, the
 * plan's fed step (its connection, its collection, the total of its progress), the totals, and the messages, so that
 * the Rust says the same.
 */
import { writeFileSync } from 'node:fs';
import type { Json } from '../../src/shared/engine-request';
import type { FedStepTotals, FedTotals } from '../../src/features/backup/types';
import { fedSummary } from '../../src/features/transfer/ends/summary';
import { fedStep } from '../../src/features/transfer/types';
import { noDanger, type Plan } from '../../src/shared/feature';
import type { Target } from '../../src/shared/target';
import { contextOn, local, ordersOn, staging } from '../../test/unit/transfer/harness';

const out = process.argv[process.argv.length - 1] ?? '.';

interface Into {
  readonly connection: string;
  readonly collection: string;
  readonly total?: number;
}

function planInto(into: Into): Plan {
  const on = { connection: into.connection as typeof local.id, database: 'shop', collection: into.collection };
  const step = fedStep(
    on,
    {
      method: 'insertMany',
      options: { ordered: false },
      from: 'documents',
      feed: { kind: 'documents', documents: [] },
    },
    ordersOn(),
    { title: 'Working', ...(into.total === undefined ? {} : { total: into.total, unit: 'documents' }) },
  );
  return { title: 'Plan', steps: [step], danger: noDanger, undo: { cannot: '' }, publishes: false, after: [] };
}

function counted(more: Partial<FedStepTotals> = {}): FedStepTotals {
  return { database: 'shop', collection: 'orders', read: 100, inserted: 100, duplicates: 0, failed: 0, ...more };
}

function totals(more: Partial<FedTotals> = {}): FedTotals {
  return {
    milliseconds: 1500,
    steps: [counted()],
    indexes: { created: 0, failed: [] },
    ended: 'done',
    recorded: 1,
    ...more,
  };
}

const shop: Target = { kind: 'database', connection: local.id, database: 'shop' };
const toStaging = { connection: staging.id, collection: 'orders' };
const toLocal = { connection: local.id, collection: 'orders' };

/** A call: the feature, its target, where its plan writes, the totals. */
interface Call {
  readonly feature: string;
  readonly target: Target;
  readonly into: Into;
  readonly totals: FedTotals;
}

const calls: Readonly<Record<string, Call>> = {
  'copy-done': {
    feature: 'transfer.copy-collection',
    target: ordersOn(),
    into: toStaging,
    totals: totals({ indexes: { created: 2, failed: [] } }),
  },
  'copy-warned': {
    feature: 'transfer.copy-collection',
    target: ordersOn(),
    into: toStaging,
    totals: totals({
      steps: [counted({ inserted: 98, failed: 2, firstOtherError: 'too big', firstError: 'too big' })],
      indexes: { created: 0, failed: [{ index: 'at_1', on: 'orders', error: 'bad key' }] },
      notRecorded: 'too many documents',
    }),
  },
  'copy-cancelled': {
    feature: 'transfer.copy-collection',
    target: ordersOn(),
    into: { ...toStaging, total: 1000 },
    totals: totals({ ended: 'cancelled', steps: [counted({ read: 400, inserted: 400 })] }),
  },
  'copy-failed': {
    feature: 'transfer.copy-collection',
    target: ordersOn(),
    into: toStaging,
    totals: totals({ ended: 'failed', error: 'not primary', steps: [counted({ inserted: 10 })] }),
  },
  'import-done': { feature: 'transfer.import', target: ordersOn(), into: { ...toLocal, total: 100 }, totals: totals() },
  'import-warned': {
    feature: 'transfer.import',
    target: ordersOn(),
    into: { ...toLocal, total: 100 },
    totals: totals({ steps: [counted({ inserted: 97, duplicates: 3, firstError: 'E11000 duplicate key' })] }),
  },
  'import-cancelled': {
    feature: 'transfer.import',
    target: ordersOn(),
    into: toLocal,
    totals: totals({ ended: 'cancelled', steps: [counted({ read: 40, inserted: 40 })] }),
  },
  'import-failed': {
    feature: 'transfer.import',
    target: ordersOn(),
    into: toLocal,
    totals: totals({ ended: 'failed', error: 'not primary' }),
  },
  'generate-here': { feature: 'transfer.generate', target: ordersOn(), into: toLocal, totals: totals() },
  'generate-there': { feature: 'transfer.generate', target: ordersOn(), into: toStaging, totals: totals() },
  'generate-refused': {
    feature: 'transfer.generate',
    target: ordersOn(),
    into: toLocal,
    totals: totals({ steps: [counted({ inserted: 95, duplicates: 5, firstError: 'E11000 duplicate key' })] }),
  },
  'generate-cancelled': {
    feature: 'transfer.generate',
    target: ordersOn(),
    into: { ...toLocal, total: 1000 },
    totals: totals({ ended: 'cancelled', steps: [counted({ read: 300, inserted: 300 })] }),
  },
  'generate-failed': {
    feature: 'transfer.generate',
    target: ordersOn(),
    into: toLocal,
    totals: totals({ ended: 'failed', error: 'disk full', steps: [counted({ inserted: 300 })] }),
  },
  'restore-done': { feature: 'backup.restore', target: shop, into: toLocal, totals: totals() },
  'restore-cancelled': {
    feature: 'backup.restore',
    target: shop,
    into: toLocal,
    totals: totals({ ended: 'cancelled' }),
  },
  'restore-warned': {
    feature: 'backup.restore',
    target: shop,
    into: toLocal,
    totals: totals({
      steps: [counted({ inserted: 90, duplicates: 5, failed: 5, firstOtherError: 'validation failed' })],
      recorded: 2,
    }),
  },
  other: { feature: 'document.insert', target: ordersOn(), into: toStaging, totals: totals() },
};

const fixture = Object.fromEntries(
  Object.entries(calls).map(([name, call]) => [
    name,
    {
      ...call,
      target: call.target as unknown as Json,
      into: call.into as unknown as Json,
      totals: call.totals as unknown as Json,
      after: (fedSummary(contextOn(call.target, call.feature), planInto(call.into), call.totals) ??
        null) as unknown as Json,
    },
  ]),
);

writeFileSync(`${out}/summary.json`, `${JSON.stringify(fixture, null, 2)}\n`);
