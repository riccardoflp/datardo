// Writes the JSON fixtures of the Rust tests of CSV writing and reading, of reading an import file and of the pieces
// an export writes:
// node scripts/run-ts.mjs "$PWD" scripts/fixtures/transfer-csv.ts core/features/tests/fixtures/transfer
// npx prettier --write core/features/tests/fixtures/transfer/{csv,import-files,export}.json
/* eslint-disable max-lines -- a script run once, which lists every case of the area beside the call that gives it */
/**
 * What `transfer.csv-write`, `transfer.csv-read`, `transfer.import-files` and `transfer.export` give for tricky values:
 * every wrapper of Extended JSON, dates beyond the range of a `Date`, cells with quotes, commas, line breaks, white
 * space at their ends and characters beyond ASCII, expanded arrays, CSV with a byte order mark, CRLF, quoted fields,
 * dotted headers and cells that look like numbers, switches or dates, and the errors of `JSON.parse`. Results are kept
 * as the text `JSON.stringify` writes of them, so that the Rust compares the same bytes, keys in the same order.
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { cellValue, csvToDocuments, parseCsv } from '../../src/features/transfer/csv-read';
import { csvTable, csvValue, plainColumns, toCsv, type CsvColumn } from '../../src/features/transfer/csv-write';
import {
  csvExport,
  exportEnd,
  exportMessage,
  exportPieces,
  exportRequest,
  relaxed,
  writingStage,
  type ExportWriterArgs,
} from '../../src/features/transfer/export';
import { parseImport } from '../../src/features/transfer/import-files';
import { canonical } from '../../src/features/transfer/values/canonical';
import type { Json } from '../../src/shared/engine-request';

const out = process.argv[process.argv.length - 1] ?? '.';

function attempt(run: () => unknown): { readonly json: string } | { readonly error: string } {
  try {
    return { json: JSON.stringify(run()) };
  } catch (error: unknown) {
    return { error: error instanceof Error ? error.message : String(error) };
  }
}

const column = (key: string, more: Partial<CsvColumn> = {}): CsvColumn => ({
  path: key.split('.'),
  key,
  array: false,
  ...more,
});

// ---------------------------------------------------------------------------------------------------------------
// CSV writing.
// ---------------------------------------------------------------------------------------------------------------

const cellValues: readonly unknown[] = [
  null,
  'plain',
  '',
  ' padded ',
  'say "hi"',
  'a,b',
  'two\nlines',
  'cr\rhere',
  'tab\t',
  '\u00a0nbsp',
  'ünïcødé 😀 中文',
  0,
  42,
  -7,
  1.5,
  0.1,
  1e21,
  1e-7,
  123456789012345680000,
  true,
  false,
  [],
  [1, 'x', null, { a: 1 }],
  {},
  { a: 1, b: { c: [true] } },
  { b: 1, 2: 'two', a: 3 },
  { $oid: '64b000000000000000000001' },
  { $numberInt: '42' },
  { $numberLong: '9007199254740993' },
  { $numberDouble: '42.0' },
  { $numberDouble: 'NaN' },
  { $numberDouble: '-Infinity' },
  { $numberDecimal: '1.50' },
  { $date: '2024-01-02T03:04:05.000Z' },
  { $date: { $numberLong: '0' } },
  { $date: { $numberLong: '-1' } },
  { $date: { $numberLong: '1704067200123' } },
  { $date: { $numberLong: '253402300800000' } },
  { $date: { $numberLong: '-62198755200001' } },
  { $date: { $numberLong: '8640000000000000' } },
  { $date: { $numberLong: '8640000000000001' } },
  { $date: { $numberLong: '-8640000000000000' } },
  { $date: { $numberLong: 'abc' } },
  { $date: 12 },
  { $binary: { base64: 'AQID', subType: '00' } },
  { $uuid: '00112233-4455-6677-8899-aabbccddeeff' },
  { $regularExpression: { pattern: '^a"b', options: 'i' } },
  { $timestamp: { t: 1, i: 2 } },
  { $minKey: 1 },
  { $maxKey: 1 },
  { $symbol: 'sym' },
  { $code: 'function () { return "x"; }' },
  { $code: 'x', $scope: { y: 1 } },
  { $undefined: true },
  { $dbPointer: { $ref: 'c', $id: { $oid: '64b000000000000000000001' } } },
  { $oid: { nested: true } },
  { $numberInt: null },
  { $oid: 'a', extra: 1 },
];

const cells = cellValues.map((value) => ({ value: JSON.stringify(value), cell: csvValue(value) }));

const csvTables: readonly (readonly string[])[][] = [
  [
    ['a', 'b'],
    ['1', 'x,y'],
  ],
  [[' padded'], ['padded '], ['in side']],
  [['say "hi"', '"', '""']],
  [['line\nbreak', 'cr\rhere', 'crlf\r\nhere']],
  [['\ttab', 'nbsp\u00a0', '\u2028sep', 'ü', '😀']],
  [[''], ['', ''], []],
  [['=1+2', '-3', '@x']],
];

const csvTexts = csvTables.map((table) => ({ table, text: toCsv(table) }));

const expanded: readonly CsvColumn[] = [
  column('_id'),
  column('name'),
  column('address', {
    children: [column('address.city'), column('address.geo', { children: [column('address.geo.lat')] })],
  }),
  column('items', { array: true, children: [column('items.sku'), column('items.qty')] }),
  column('tags', { array: true, children: [column('tags.name')] }),
];

const tableDocuments: readonly Record<string, unknown>[] = [
  { _id: 1, name: 'a', address: { city: 'Rome', geo: { lat: 41.9 } }, items: [{ sku: 'x', qty: 1 }, { sku: 'y' }] },
  { _id: 2, name: 'b, "quoted"', items: [] },
  { _id: 3, address: 'not a document', items: ['scalar', { sku: 'z' }, null], tags: [{ name: 't1' }] },
  { _id: 4, items: { sku: 'single' }, tags: [{ name: 't1' }, { name: 't2' }, { name: 't3' }] },
  { _id: { $oid: '64b000000000000000000001' }, at: { $date: { $numberLong: '0' } }, items: [[1, 2], { qty: 3 }] },
  { name: 'no id', address: { geo: { lat: { $numberDouble: '1.5' } } }, items: 'text' },
  { $oid: '64b000000000000000000009' },
];

const plainDocuments: readonly Record<string, unknown>[] = [
  { b: 1, _id: 1 },
  { c: 'x', 2: 'two', _id: 2, b: [1, { a: 1 }] },
  { d: null },
  {},
];

const csvWriteTables = [
  { documents: tableDocuments, columns: expanded, table: csvTable(tableDocuments, expanded) },
  {
    documents: plainDocuments,
    columns: plainColumns(plainDocuments),
    table: csvTable(plainDocuments, plainColumns(plainDocuments)),
  },
  {
    documents: tableDocuments,
    columns: [column('items', { array: true, children: [] }), column('name')],
    table: csvTable(tableDocuments, [column('items', { array: true, children: [] }), column('name')]),
  },
  {
    documents: tableDocuments,
    columns: [column('address', { children: [] }), column('name')],
    table: csvTable(tableDocuments, [column('address', { children: [] }), column('name')]),
  },
  {
    documents: [{ a: { b: [{ c: 1 }, { c: 2 }] } }],
    columns: [column('a', { children: [column('a.b', { array: true, children: [column('a.b.c')] })] })],
    table: csvTable(
      [{ a: { b: [{ c: 1 }, { c: 2 }] } }],
      [column('a', { children: [column('a.b', { array: true, children: [column('a.b.c')] })] })],
    ),
  },
];

// ---------------------------------------------------------------------------------------------------------------
// CSV reading.
// ---------------------------------------------------------------------------------------------------------------

const parsedTexts: readonly string[] = [
  '',
  '\n\n',
  'a',
  'a,b\n1,2',
  'a,b\r1,2\r',
  '\ufeffa,b\r\n1,2\r\n\r\n',
  'a,b\r\n,\r\n',
  ',',
  '"a ""quoted"" word"',
  'a"b,c',
  '"open',
  '"a,b","c\r\nd"\r\n"e"',
  '"x"y,z',
  '"","" ,"\n"',
  ' a , b ',
  'ü,😀\n中,文',
  '"a"\r',
  'a,"',
  '\ufeff',
  '\ufeff\ufeffa',
  'a,,\n,,\n',
  'x\r\r\ny',
];

const parsed = parsedTexts.map((text) => ({ text, ...attempt(() => parseCsv(text)) }));

const rawCells: readonly (readonly [string, string])[] = [
  ['0', 'v'],
  ['-0', 'v'],
  ['00123', 'v'],
  ['123', 'v'],
  ['-123', 'v'],
  ['+5', 'v'],
  ['9007199254740991', 'v'],
  ['9007199254740992', 'v'],
  ['-9007199254740993', 'v'],
  ['12345678901234567890', 'v'],
  ['1e3', 'v'],
  ['1E-3', 'v'],
  ['1.5', 'v'],
  ['.5', 'v'],
  ['-.5e+2', 'v'],
  ['5.', 'v'],
  ['01.5', 'v'],
  ['0.10', 'v'],
  ['1e400', 'v'],
  ['1.7976931348623157e308', 'v'],
  ['true', 'v'],
  ['True', 'v'],
  ['false', 'v'],
  ['null', 'v'],
  ['NULL', 'v'],
  ['2024-01-02', 'v'],
  ['2024-01-02T03:04:05Z', 'v'],
  ['2024-01-02T03:04:05.678Z', 'v'],
  ['2024-01-02T03:04:05+01:00', 'v'],
  ['2024-13-45T99:99:99Z', 'v'],
  ['64b000000000000000000001', 'ref'],
  ['64b000000000000000000001', '_id'],
  ['64B00000000000000000000A', '_id'],
  ['64b00000000000000000000', '_id'],
  ['{nope', 'v'],
  ['{"a":1,"b":[1,2.5,"x"]}', 'v'],
  ['[1,2]', 'v'],
  ['[1,2', 'v'],
  ['{"$oid":"64b000000000000000000001"}', 'v'],
  [' 12', 'v'],
  ['12 ', 'v'],
  ['text', 'v'],
  ['ünïcødé', 'v'],
];

const cellReads = rawCells.map(([raw, key]) => ({
  raw,
  key,
  value: JSON.stringify(cellValue(raw, key)),
  canonical: attempt(() => canonical(cellValue(raw, key))),
}));

const documentRows: readonly (readonly (readonly string[])[])[] = [
  [],
  [[]],
  [['a']],
  [
    ['a.b', 'a.c', 'd'],
    ['1', '', 'x'],
  ],
  [
    [' a.b ', 'a', 'a.c'],
    ['1', '2', '3'],
  ],
  [
    ['a', 'a.b'],
    ['1', '2'],
  ],
  [
    ['a.b', 'a'],
    ['1', '2'],
  ],
  [
    ['a', 'b'],
    ['1', '2', '3'],
  ],
  [['a', 'b'], ['1'], ['1', '2'], ['1', '2', '3']],
  [
    ['x..y', '', '.'],
    ['1', '2', '3'],
  ],
  [
    ['2', 'b', '1'],
    ['x', 'y', 'z'],
  ],
  [
    ['_id', 'ref'],
    ['64b000000000000000000001', '64b000000000000000000001'],
  ],
];

const documentReads = documentRows.map((rows) => ({ rows, ...attempt(() => csvToDocuments(rows)) }));

// ---------------------------------------------------------------------------------------------------------------
// Import files.
// ---------------------------------------------------------------------------------------------------------------

const importTexts: readonly (readonly [string, string])[] = [
  ['[{ "_id": { "$oid": "64b000000000000000000001" } }]', 'a.json'],
  ['{ "a": 1 }\n{ "a": 2 }', 'a.jsonl'],
  ['{ when: ISODate("2024-01-01T00:00:00Z") }', 'a.json'],
  ['{"price":{"$numberDouble":"42.0"}}', 'a.json'],
  ['{ "n": 3000000000 }', 'a.json'],
  ['{\n  "a": 1,\n  "b": [\n    2\n  ]\n}', 'a.json'],
  ['[1, 2]', 'a.json'],
  ['{ "a": 1 }\n{ oops', 'a.json'],
  ['{ "a": 1 }', 'DATA.CSV'],
  ['\ufeff[{ "a": 1 }]', 'a.json'],
  ['{"a":1}\n\n   \n{"a":2}\n', 'a.jsonl'],
  ['  \n ', 'a.json'],
  ['[', 'a.json'],
  ['[1,]', 'a.json'],
  ['{ "a": 1 }\r\n{ "a": 2 }\r{ "a": 3 }', 'a.jsonl'],
  ['{ "a": 1, }', 'a.json'],
  ['{ a: 1 }\n{ b: 2 }', 'a.jsonl'],
  ['{ "a": 1 }\nnot json\n', 'a.jsonl'],
  ['oops\n{ "a": 1 }', 'a.jsonl'],
  ['oops', 'a.jsonl'],
  ['{\n  a: 1,\n  b: oops\n}', 'a.json'],
  ['"text"', 'a.json'],
  ['{ "a": 1 }\n42', 'a.jsonl'],
  ['[{ "a": 1 }, "x"]', 'a.json'],
  ['{"b":1,"2":2,"a":{"$date":"2024-01-01T00:00:00Z"}}', 'a.json'],
  ['{"a":1,"a":2,"b":3}', 'a.json'],
  ['{"n":1e400,"m":-1e400,"z":-0,"f":1.5,"big":9007199254740993}', 'a.json'],
  ['{"s":"\\u00e9\\n\\t\\"\\\\\\/"}', 'a.json'],
  ['{"$oid":"64b000000000000000000001"}', 'a.json'],
  [`${'{"a":'.repeat(150)}1${'}'.repeat(150)}`, 'a.json'],
  [`${'{a:'.repeat(150)}1${'}'.repeat(150)}`, 'a.json'],
  [`${'['.repeat(20000)}${']'.repeat(20000)}`, 'a.json'],
  ['_id,customer.name,n\n64b000000000000000000001,Ada,12.5\n', 'orders.csv'],
  ['a,b\n1,2,3\n', 'orders.csv'],
  ['"open', 'orders.csv'],
  ['_id\n', 'orders.csv'],
  ['{"d":{"$date":"not a date"}}', 'a.json'],
  ['{"u":{"$uuid":"00112233-4455-6677-8899-aabbccddeeff"}}', 'a.json'],
];

const imports = importTexts.map(([text, fileName]) => ({
  text,
  fileName,
  ...attempt(() => parseImport(text, fileName)),
}));

// The errors `JSON.parse` gives, which an import shows after the number of the line.
const jsonTexts: readonly string[] = [
  '',
  ' ',
  '{ oops',
  '[',
  '{',
  '{"a"',
  '{"a":',
  '{"a":1',
  '{"a":1,',
  '[1',
  '[1,',
  '{"a":1,}',
  '[1,]',
  '{"a" 1}',
  '"abc',
  '"a\u0001"',
  '"\\x"',
  '"\\u12g4"',
  '"\\u12',
  '"\\',
  '-',
  '-x',
  '1e',
  '1e+',
  '1.',
  '1.x',
  '1 2',
  'x',
  'abcdefghijklmnopqrstuvwxyz0123456789',
  'abcdefghijklmnopqrst',
  'abcdefghijklmnopqrstu',
  '[1, 2, 3, 4, 5, 6, 7, 8, 9, 10 x 11, 12, 13, 14, 15, 16]',
  '[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14 x',
  '01',
  '-01',
  '{"a":1} x',
  'tru',
  'trux',
  'nul',
  'nulL',
  'falsy',
  '[1 2]',
  '{"a":1 "b":2}',
  '{1:2}',
  'undefined',
  'NaN',
  'Infinity',
  '[object Object]',
  '-Infinity',
  '{"a": 1, 2}',
  '\n\n  {\n "a" 1}',
  '\r\n{\r"a"\n\r:x}',
  '\r\n\r\n{"a" 1}',
  '\r\r\n\n{1}',
  '[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, }, 13, 14, 15]',
  '[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, ]',
  '[        }                    ]',
  '[         }                    ]',
  '[                    }         ]',
  '[                     }         ]',
  'tr1',
  'tr"',
  'tr ue',
  '"\\中"',
  '"\\ü"',
  '{"a":1,"b":[1,{"c":"d"}],"e":{}}',
  '{"é": ü}',
  '{"a":1}\u00a0',
  '\ufeff{}',
  "{'a':1}",
  '[1,2,3]]',
  '{"a":[}',
  ':',
  ',',
  '}',
  '{"a":1}}',
  '"\\uD83D\\uDE00"',
  '{"a":-0.5e-3,"b":0,"c":10E2}',
  '[true,false,null,"",{},[]]',
];

const jsonParses = jsonTexts.map((text) => ({ text, ...attempt(() => JSON.parse(text) as unknown) }));

// ---------------------------------------------------------------------------------------------------------------
// Export.
// ---------------------------------------------------------------------------------------------------------------

const exportDocuments: readonly Json[] = [
  {
    _id: { $oid: '64b000000000000000000001' },
    i: { $numberInt: '42' },
    neg: { $numberInt: '-7' },
    d: { $numberDouble: '42.0' },
    half: { $numberDouble: '1.5' },
    nan: { $numberDouble: 'NaN' },
    inf: { $numberDouble: 'Infinity' },
    negZero: { $numberDouble: '-0.0' },
    tiny: { $numberDouble: '1e-7' },
    huge: { $numberDouble: '1e+21' },
    l: { $numberLong: '7' },
    bigL: { $numberLong: '9007199254740993' },
    safeL: { $numberLong: '-9007199254740991' },
    m: { $numberDecimal: '1.50' },
    at: { $date: { $numberLong: '0' } },
    before: { $date: { $numberLong: '-1' } },
    y9999: { $date: { $numberLong: '253402300799999' } },
    y10000: { $date: { $numberLong: '253402300800000' } },
    far: { $date: { $numberLong: '8640000000000001' } },
    textDate: { $date: '2024-01-01T00:00:00Z' },
    bin: { $binary: { base64: 'AQID', subType: '00' } },
    re: { $regularExpression: { pattern: '^a', options: 'i' } },
    ts: { $timestamp: { t: 1, i: 2 } },
    min: { $minKey: 1 },
    code: { $code: 'x', $scope: { y: { $numberInt: '1' } } },
    nested: { a: [{ $numberInt: '1' }, { b: { $numberLong: '2' } }], 2: 'two', 1: [] },
    text: 'say "hi", \n ü 😀 \u2028',
    empty: {},
    list: [],
    nothing: null,
    yes: true,
  },
  { _id: { $numberInt: '2' }, name: 'second' },
];

const pieces = {
  jsonl: exportPieces('jsonl', exportDocuments, 0),
  jsonFirst: exportPieces('json', exportDocuments, 0),
  jsonLater: exportPieces('json', exportDocuments, 5),
  jsonOne: exportPieces('json', [{ a: { $numberInt: '1' } }], 0) + exportEnd('json', 1),
  endJson0: exportEnd('json', 0),
  endJson3: exportEnd('json', 3),
  endJsonl: exportEnd('jsonl', 3),
  relaxed: JSON.stringify(exportDocuments.map(relaxed)),
  csvPlain: csvExport(exportDocuments),
  csvColumns: csvExport(exportDocuments, [
    column('name'),
    column('nested', { children: [column('nested.a', { array: true, children: [column('nested.a.b')] })] }),
    column('at'),
  ]),
  csvNone: csvExport([]),
  csvNotObjects: csvExport([1, 'x', [{ a: 1 }], { a: { $numberInt: '1' } }]),
};

const writerArgs: ExportWriterArgs = {
  task: null,
  connection: 'c-local' as ExportWriterArgs['connection'],
  database: 'shop',
  collection: 'orders',
  format: 'jsonl',
  filter: '',
  projection: '',
  batchSize: 1000,
};

const requests = [
  writerArgs,
  {
    ...writerArgs,
    filter: '{ status: "active", n: 1.5 }',
    projection: '{ _id: 0 }',
    sort: '{ at: -1 }',
    skip: 100,
    limit: 50,
  },
  { ...writerArgs, filter: '  ', sort: '', ids: [{ $oid: '64b000000000000000000001' }, { $numberInt: '7' }] },
  {
    ...writerArgs,
    pipeline: ['{ $match: { a: 1 } }', '{ $project: { b: 1 } }'],
    ids: [{ $numberInt: '7' }],
    skip: 0,
    limit: 10,
  },
  { ...writerArgs, pipeline: [], filter: '{ ignored: 1 }' },
  { ...writerArgs, database: null, collection: null, filter: '{ when: ISODate("2024-01-01") }' },
  { ...writerArgs, filter: '{ status: ' },
].map((args) => ({ args, ...attempt(() => exportRequest(args)) }));

const messages = [
  exportMessage(writerArgs, { kind: 'done', documents: 1200, path: 'D:\\out\\orders.jsonl' }),
  exportMessage(
    { ...writerArgs, database: null, collection: null },
    { kind: 'done', documents: 1, path: '/tmp/a/b.csv' },
  ),
  exportMessage(writerArgs, { kind: 'done', documents: 0, path: 'trailing/' }),
  exportMessage(writerArgs, { kind: 'cancelled' }),
  exportMessage(writerArgs, { kind: 'failed', error: 'disk full' }),
].map((message) => JSON.stringify(message));

const stages = [
  undefined,
  [],
  ['{ $match: {} }'],
  ['{ $out: "x" }'],
  ['{ $match: {} }', '  {"$merge": { into: "x" } }'],
  ["{ '$out' : 'x' }"],
  ['{\n\t$merge\n:1}'],
  ['{ $outx: 1 }'],
  ['{ $merger: 1 }'],
  ['[{ $out: 1 }]'],
  ['{ "$out\': 1 }'],
  ['{\u00a0$out: 1 }'],
].map((pipeline) => ({ pipeline, stage: writingStage(pipeline) ?? null }));

mkdirSync(out, { recursive: true });
const write = (name: string, value: unknown): void => {
  writeFileSync(`${out}/${name}`, `${JSON.stringify(value, null, 2)}\n`);
};
write('csv.json', { cells, csvTexts, csvWriteTables, parsed, cellReads, documentReads });
write('import-files.json', { imports, jsonParses });
write('export.json', { pieces, requests, messages, stages });
