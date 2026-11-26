// Writes the JSON fixtures of the Rust codegen tests: TZ=UTC node scripts/run-ts.mjs "$PWD" scripts/fixtures/codegen.ts core/features/tests/fixtures/codegen
// (then npx prettier --write core/features/tests/fixtures/codegen)
/**
 * Writes the fixtures of the Rust port of the code generators (`codegen.source`, `codegen.types` and the six
 * languages): for each query and target, the code each language wrote; for each value, what `written` gave in each
 * language; for each source of the Code section, what `codeQuery` gave. The Rust must give the same text, byte for
 * byte.
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { codeQuery, type CodeQuery, type CodeSource, type CodeTarget } from '../../src/features/codegen/source';
import { codeLanguages, generatedCode, written } from '../../src/features/codegen/types';
import type { ChartOptions, EditorStage, ParsedText } from '../../src/features/chart/types';
import type { Json } from '../../src/shared/engine-request';
import {
  date,
  emptyFind,
  everyType,
  findExample,
  findFilter,
  int,
  lines,
  pipelineExample,
  pipelineStages,
  program,
} from '../../test/unit/codegen/queries';

const out = process.argv[process.argv.length - 1] ?? '.';

/** Values at the edges: odd keys, odd numbers, odd types, long texts, deep nesting. */
const edges: readonly Json[] = [
  { '10': 'ten', '2': 'two', b: 1, '01': 'zero one', 'a-b': true, $in: [1, 2], _x$: null, é: 'accent' },
  { text: 'tab\there "quoted" back\\slash\nline \u0001 \u2028 é 😀', empty: '' },
  { n: 0.1, big: 1e21, small: 1e-7, negative: -5, huge: 1.5e20, three: 3000000000, max: 9007199254740992 },
  { $numberDouble: '-0' },
  { $numberDouble: '1e300' },
  { $numberDouble: '-3000000000' },
  { $numberInt: '-2147483648' },
  { $numberDouble: 'not a number' },
  { $regularExpression: { pattern: 'a/b\\/c\\d', options: 'ims' } },
  { $regularExpression: { pattern: '', options: '' } },
  { $regularExpression: { pattern: 'x', options: 'gu' } },
  { $binary: { base64: 'AAECAwQFBgcICQoLDA0ODw==', subType: '04' } },
  { $binary: { base64: 'AQID', subType: '04' } },
  { $binary: { base64: 'AQID', subType: '80' } },
  { $binary: { base64: 'AQID', subType: '' } },
  { $binary: { base64: 'AQID', subType: 'zz' } },
  { $binary: { base64: 'AQID', subType: '-1' } },
  { $binary: { base64: 'AQID', subType: '100' } },
  { $binary: { base64: 'AQID' } },
  { $binary: { base64: '', subType: '05' } },
  { $uuid: '3b241101-e2bb-4255-8caf-4136c566a962' },
  { $uuid: 'abc' },
  { $uuid: 'zz12-3' },
  { $date: '2024-03-01T10:20:30.456Z' },
  { $date: '2024-03-01T10:20:30.456+05:30' },
  { $date: { $numberLong: '-62198755200000' } },
  { $date: { $numberLong: '253402300800000' } },
  { $date: { $numberLong: '8640000000000001' } },
  { $date: { $numberLong: '-1' } },
  { $date: 1700000000000 },
  { $date: 'nonsense' },
  { $timestamp: { t: 0, i: 0 } },
  { $timestamp: {} },
  { $code: 'function () { return "x"; }' },
  { $code: 'x', $scope: { a: 1 } },
  { $symbol: 'sym' },
  { $undefined: true },
  { $minKey: 1, extra: 2 },
  { $oid: 42 },
  { $numberLong: '-9223372036854775808' },
  { $numberDecimal: '1E+400' },
  { $unknown: 1 },
  [],
  [[], [[]], {}, [{}]],
  [int(1), [int(2), [int(3), [int(4), { deep: { deeper: { deepest: 'x'.repeat(70) } } }]]]],
  { long: 'y'.repeat(100), list: Array.from({ length: 30 }, (_, at) => int(at)) },
  { a: { b: { c: { d: { e: { f: { g: { h: 'nested and long enough to break the lines at last' } } } } } } } },
  'a plain string',
  true,
  null,
  12.5,
];

const longFilter = {
  customer: {
    $in: Array.from({ length: 12 }, (_, at) => ({ $oid: `65f1c0de9a1b2c3d4e5f6a${String(at).padStart(2, '0')}` })),
  },
  createdAt: { $gte: date('2024-01-01T00:00:00.000Z'), $lt: date('2024-02-01T00:00:00.000Z') },
  amount: { $numberDecimal: '19.99' },
};

const queries: readonly CodeQuery[] = [
  findExample,
  pipelineExample,
  emptyFind,
  { kind: 'find', filter: everyType, sort: { at: -1 } },
  { kind: 'find', filter: findFilter },
  { kind: 'find', filter: { status: 'paid' }, sort: { at: int(1) } },
  { kind: 'find', filter: findFilter, projection: { total: 1 } },
  { kind: 'find', filter: longFilter, projection: { _id: int(0), name: int(1) }, sort: { b: int(1), a: int(-1) } },
  { kind: 'find', filter: { $oid: '65f1c0de9a1b2c3d4e5f6a7b' } },
  { kind: 'find', filter: { '2': 'two', '1': 'one', z: 0 }, sort: { '3': int(1), y: int(1) } },
  { kind: 'aggregate', pipeline: [] },
  { kind: 'aggregate', pipeline: [{ $limit: int(1) }] },
  { kind: 'aggregate', pipeline: [{ $match: { a: 1 } }, { $limit: int(5) }] },
  { kind: 'aggregate', pipeline: [{ $match: { a: 1 } }, { $skip: int(5) }, { $limit: int(5) }] },
  { kind: 'aggregate', pipeline: [{ $match: longFilter }, { $sort: { createdAt: int(-1) } }, { $count: 'n' }] },
  { kind: 'aggregate', pipeline: [{ $match: everyType }] },
  {
    kind: 'aggregate',
    pipeline: edges
      .filter((edge) => typeof edge === 'object' && edge !== null && !Array.isArray(edge))
      .map((edge) => ({ $match: { edge } })),
  },
  { kind: 'find', filter: { edges } },
];

const targets: readonly CodeTarget[] = [
  lines,
  program,
  { database: 'my "db"\n', collection: 'a.b-c é', program: true },
  { database: 'x', collection: 'paidOrders', program: false },
];

mkdirSync(out, { recursive: true });

const code = queries.flatMap((query) =>
  targets.map((target) => ({
    query,
    target,
    code: Object.fromEntries(codeLanguages.map(({ language }) => [language, generatedCode(language, query, target)])),
  })),
);
writeFileSync(`${out}/code.json`, `${JSON.stringify(code, null, 2)}\n`);

const values = [...edges, everyType, findFilter, ...pipelineStages].map((value) => ({
  value,
  written: Object.fromEntries(codeLanguages.map(({ language }) => [language, written(value, language)])),
}));
writeFileSync(`${out}/written.json`, `${JSON.stringify(values, null, 2)}\n`);

const empty: ParsedText = { kind: 'empty' };
const on = { database: 'shop', collection: 'orders' };

function value(json: Json): ParsedText {
  return { kind: 'value', value: json };
}

function stages(enabled: readonly boolean[], bodies: readonly ParsedText[] = []): EditorStage[] {
  return pipelineStages.map((stage, index) => {
    const [name, body] = Object.entries(stage as Record<string, Json>)[0] ?? ['', null];
    return { name, body: bodies[index] ?? value(body), enabled: enabled[index] ?? true };
  });
}

const charts: readonly ChartOptions[] = [
  { type: 'bar', first: 'status', value: 'count', limit: 20 },
  { type: 'line', first: 'createdAt', second: 'total', value: 'sum', series: 'status', unit: 'month', limit: 500 },
  { type: 'pie', first: 'status', second: 'total', value: 'avg', limit: 10 },
  { type: 'scatter', first: 'x', second: 'y', value: 'count', series: 'kind', limit: 1000 },
  { type: 'histogram', first: 'total', value: 'count', limit: 20 },
];

const sources: CodeSource[] = [
  { ...on, kind: 'find', filter: empty, projection: empty, sort: empty },
  { ...on, kind: 'find', filter: value(findFilter), projection: value({ total: int(1) }), sort: value({}) },
  { ...on, kind: 'find', filter: value({}), projection: value({}), sort: value({ a: int(1) }) },
  { ...on, kind: 'find', filter: value({ $oid: '65f1c0de9a1b2c3d4e5f6a7b' }), projection: empty, sort: empty },
  { ...on, kind: 'find', filter: value(null), projection: empty, sort: empty },
  { ...on, kind: 'find', filter: empty, projection: { kind: 'invalid', message: 'bad' }, sort: value('x') },
  { ...on, kind: 'find', filter: value([int(1)]), projection: { kind: 'invalid', message: 'bad' }, sort: empty },
  { ...on, kind: 'find', filter: empty, projection: empty, sort: value(int(1)) },
  { ...on, kind: 'aggregate', stages: [] },
  { ...on, kind: 'aggregate', stages: stages([true, true, true, true]) },
  { ...on, kind: 'aggregate', stages: stages([false, false, false, false]) },
  { ...on, kind: 'aggregate', stages: stages([true, false, true, true], [empty]) },
  {
    ...on,
    kind: 'aggregate',
    stages: stages(
      [true, false, true, true],
      [value({}), { kind: 'invalid', message: 'skipped' }, { kind: 'invalid', message: 'Unexpected token' }],
    ),
  },
  ...charts.flatMap((chart): CodeSource[] => [
    { ...on, kind: 'chart', chart, source: { kind: 'filter', filter: empty } },
    { ...on, kind: 'chart', chart, source: { kind: 'filter', filter: value({ total: { $gte: int(100) } }) } },
    { ...on, kind: 'chart', chart, source: { kind: 'pipeline', stages: stages([true, true, false, true]), shown: 2 } },
  ]),
  { ...on, kind: 'chart', chart: charts[0] as ChartOptions, source: { kind: 'filter', filter: value({}) } },
  { ...on, kind: 'chart', chart: charts[0] as ChartOptions, source: { kind: 'filter', filter: value('x') } },
  {
    ...on,
    kind: 'chart',
    chart: charts[0] as ChartOptions,
    source: { kind: 'filter', filter: { kind: 'invalid', message: 'oops' } },
  },
  {
    ...on,
    kind: 'chart',
    chart: charts[0] as ChartOptions,
    source: {
      kind: 'pipeline',
      stages: stages([true, true, true, true], [{ kind: 'invalid', message: 'oops' }]),
      shown: 0,
    },
  },
];
const sourceCases = sources.map((source) => ({ source, result: codeQuery(source) }));
writeFileSync(`${out}/source.json`, `${JSON.stringify(sourceCases, null, 2)}\n`);
