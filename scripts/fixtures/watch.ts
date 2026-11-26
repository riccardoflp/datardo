// Writes the JSON fixtures of the Rust watch tests: node scripts/run-ts.mjs "$PWD" scripts/fixtures/watch.ts core/features/tests/fixtures/watch
/**
 * Writes the fixtures of the Rust port of the Watch changes area: the change events of
 * `test/unit/watch/operations.test.ts` as `watch.event-summary` makes them, by name (the Rust tests check that the
 * port makes the same), and the outcome TypeScript gives for each start of the tests of the controls, of
 * `watch.copy-events`, `watch.export`, `watch.enable-pre-images` and `watch.show`, and what `watch.stream` sends, to
 * compare whole.
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { plan as clear } from '../../src/features/watch/clear';
import { plan as copyEvents } from '../../src/features/watch/copy-events';
import { plan as enablePreImages } from '../../src/features/watch/enable-pre-images';
import { plan as exportEvents } from '../../src/features/watch/export';
import { plan as remember } from '../../src/features/watch/page/remember';
import { plan as pause } from '../../src/features/watch/pause';
import { plan as resume } from '../../src/features/watch/resume';
import { plan as show } from '../../src/features/watch/show';
import { plan as stop } from '../../src/features/watch/stop';
import { feature as streamFeature, request as streamRequest, streamArgs } from '../../src/features/watch/stream';
import type { Json } from '../../src/shared/engine-request';
import type { Answers, Context, Outcome } from '../../src/shared/feature';
import { contextOf } from '../../test/unit/connection/context';
import { local, mongoState } from '../../test/unit/history/recorded';
import { changeEvent, onPage, orders, pageOf, tab } from '../../test/unit/watch/page';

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
const failed = pageOf({
  status: 'error',
  filter: '{ a: 1 }',
  fullDocument: false,
  resumeToken: { _data: 'r' },
  nextNumber: 9,
});
const invalidated = pageOf({ status: 'stopped', resumeToken: { _data: 'inv' }, afterInvalidate: true, nextNumber: 4 });

type Plan = (context: Context, answers: Answers) => Outcome;
const onOrders: Context['target'] = {
  kind: 'collection',
  connection: local.id,
  database: 'shop',
  collection: 'orders',
};

const starts: readonly (readonly [string, Plan, Context, Answers])[] = [
  ['copy one', copyEvents, onPage('watch.copy-events', copied), { args: { number: 1 } }],
  ['copy shown', copyEvents, onPage('watch.copy-events', hiddenUpdate), { args: { shown: true } }],
  ['export empty', exportEvents, onPage('watch.export', pageOf()), {}],
  ['export file', exportEvents, onPage('watch.export', exported), { args: { offsetMinutes: 60 } }],
  ['export write', exportEvents, onPage('watch.export', exported), { file: 'C:\\exports\\watch-orders.jsonl' }],
  ['export which', exportEvents, onPage('watch.export', hidingDelete), {}],
  ['export shown', exportEvents, onPage('watch.export', hidingDelete), { which: 'shown', file: 'f.jsonl' }],
  ['export all', exportEvents, onPage('watch.export', hidingDelete), { which: 'all', file: 'f.jsonl' }],
  ['export long', exportEvents, onPage('watch.export', long), { file: 'f.jsonl' }],
  ['pause', pause, onPage('watch.pause', pageOf({ status: 'watching' })), {}],
  ['pause resume', pause, onPage('watch.pause', pageOf({ status: 'watching', paused: true })), {}],
  ['pause stopped', pause, onPage('watch.pause', pageOf()), {}],
  ['stop close', stop, onPage('watch.stop', pageOf({ status: 'watching' })), {}],
  ['stop start', stop, onPage('watch.stop', failed), {}],
  ['resume after', resume, onPage('watch.resume', failed), {}],
  ['resume invalidated', resume, onPage('watch.resume', invalidated), {}],
  ['resume none', resume, onPage('watch.resume', pageOf({ status: 'stopped' })), {}],
  ['clear', clear, onPage('watch.clear', pageOf()), {}],
  ['enable pre-images', enablePreImages, onPage('watch.enable-pre-images', pageOf()), {}],
  ['enable pre-images collection', enablePreImages, contextOf('watch.enable-pre-images', mongoState(), onOrders), {}],
  [
    'remember',
    remember,
    onPage('watch.visible-events:remember', pageOf()),
    { args: { fullDocument: true, filter: '{}', search: 'paid', hiddenTypes: ['drop', 'delete'] } },
  ],
  ['show orders', show, contextOf('watch.show', mongoState(), onOrders), {}],
  ['show not connected', show, contextOf('watch.show', mongoState('unknown'), onOrders), {}],
  ['show deployment', show, contextOf('watch.show', mongoState(), { kind: 'connection', connection: local.id }), {}],
];

const outcomes = starts.map(([name, plan, context, answers]) => ({ name, outcome: plan(context, answers) }));

const onTab = { kind: 'tab', tab } as const;
const args = streamArgs(tab, pageOf());
const reads = [
  ['stream watch', streamRequest(contextOf('watch.stream', mongoState(), onTab), args as unknown as Json)],
  [
    'stream build info',
    streamRequest(contextOf('watch.stream', mongoState('unknown'), onTab), args as unknown as Json),
  ],
  [
    'stream deployment after',
    streamRequest(
      contextOf('watch.stream', mongoState(), onTab),
      streamArgs(
        tab,
        pageOf(
          { resumeToken: { _data: 'inv' }, afterInvalidate: true, fullDocument: false },
          { connection: orders.connection },
        ),
        'last',
      ) as unknown as Json,
    ),
  ],
  ['stream page', streamFeature.request(contextOf('watch.stream', mongoState(), onTab), args as unknown as Json)],
].map(([name, read]) => ({ name, read }));

mkdirSync(out, { recursive: true });
writeFileSync(join(out, 'change-events.json'), `${JSON.stringify(events, null, 2)}\n`);
writeFileSync(join(out, 'outcomes.json'), `${JSON.stringify(outcomes, null, 2)}\n`);
writeFileSync(join(out, 'reads.json'), `${JSON.stringify(reads, null, 2)}\n`);
