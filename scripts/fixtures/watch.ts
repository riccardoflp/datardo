// Writes the JSON fixtures of the Rust watch tests: node scripts/run-ts.mjs "$PWD" scripts/fixtures/watch.ts core/features/tests/fixtures/watch
/**
 * Writes the fixtures of the Rust port of `watch.copy-events` and `watch.export`: the change events of
 * `test/unit/watch/operations.test.ts` as `watch.event-summary` makes them (not ported yet), by name, and the outcome
 * TypeScript gives for each start of those tests, to compare whole.
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { plan as copyEvents } from '../../src/features/watch/copy-events';
import { plan as exportEvents } from '../../src/features/watch/export';
import type { WatchPage } from '../../src/features/watch/page/state';
import type { Answers } from '../../src/shared/feature';
import { changeEvent, onPage, pageOf } from '../../test/unit/watch/page';

const out = process.argv[process.argv.length - 1] ?? '.';

const events = {
  '1': changeEvent(1),
  '2-update': changeEvent(2, 'update', { updateDescription: { updatedFields: { a: 1 } } }),
  '2-delete': changeEvent(2, 'delete'),
  '3': changeEvent(3),
  '4-update-long': changeEvent(4, 'update', { updateDescription: { updatedFields: { total: { $numberLong: '5' } } } }),
};

const copied = pageOf({ events: [events['1']] });
const hiddenUpdate = pageOf({ events: [events['1'], events['2-update'], events['3']], hiddenTypes: ['update'] });
const exported = pageOf({ events: [events['1'], events['2-delete'], events['3']] });
const hidingDelete = pageOf({ ...exported, hiddenTypes: ['delete'] });
const long = pageOf({ events: [events['4-update-long']] });

const starts: readonly (readonly [string, 'copy' | 'export', WatchPage, Answers])[] = [
  ['copy one', 'copy', copied, { args: { number: 1 } }],
  ['copy shown', 'copy', hiddenUpdate, { args: { shown: true } }],
  ['export empty', 'export', pageOf(), {}],
  ['export file', 'export', exported, { args: { offsetMinutes: 60 } }],
  ['export write', 'export', exported, { file: 'C:\\exports\\watch-orders.jsonl' }],
  ['export which', 'export', hidingDelete, {}],
  ['export shown', 'export', hidingDelete, { which: 'shown', file: 'f.jsonl' }],
  ['export all', 'export', hidingDelete, { which: 'all', file: 'f.jsonl' }],
  ['export long', 'export', long, { file: 'f.jsonl' }],
];

const outcomes = starts.map(([name, feature, page, answers]) => ({
  name,
  outcome:
    feature === 'copy'
      ? copyEvents(onPage('watch.copy-events', page), answers)
      : exportEvents(onPage('watch.export', page), answers),
}));

mkdirSync(out, { recursive: true });
writeFileSync(join(out, 'change-events.json'), `${JSON.stringify(events, null, 2)}\n`);
writeFileSync(join(out, 'outcomes.json'), `${JSON.stringify(outcomes, null, 2)}\n`);
